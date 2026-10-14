use super::*;
use crate::{
    CastTarget,
    RecoveryTargets::{Caster, LivingAllies, OpponentTarget, SceneTarget, Target},
    SpellOrigin,
};

fn cast_traits(prepared: &mut PreparedBattle, actor: ActorId) -> &mut crate::TechniqueCapabilities {
    &mut prepared
        .resources
        .technique_mut(actor.index(), CAST)
        .capabilities
}

fn fall(battle: &mut Battle, target: ActorId) {
    battle.actors[target.index()].hp = 0;
    battle.enter_death(target, &mut Vec::new());
}

fn shift(battle: &mut Battle, caster: ActorId, step: i8) -> Result<BattleFrame> {
    let mut input = ControlInput::neutral(caster);
    input.cast_target_step = step;
    battle.step(input.into())
}

fn selected(battle: &Battle, caster: ActorId) -> Option<CastTarget> {
    battle.snapshot().actors[caster.index()].cast_target
}

fn portrait(actor: ActorId, eligible: bool) -> Option<CastTarget> {
    Some(CastTarget { actor, eligible })
}

fn released(frame: &BattleFrame, actor: ActorId) -> Option<ActionId> {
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
    let mut prepared = delay::controlled_prepared(Manual, 4, CASTER_TP);
    cast_traits(&mut prepared, CASTER).target = TechniqueTarget::Ally;
    let cast = casting_definition(&mut prepared);
    cast.incantation_lead = Some(4);
    cast.self_incantation_lead = Some(3);
    cast.fallback_incantation_lead = Some(2);
    let release = Arc::make_mut(&mut cast.release);
    release.projectiles.clear();
    release.aid_response = true;
    release.recovery = vec![recovery(5, Target, heal(30))];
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
    actors.push((tests::actor(Side::Party), actors[2].1.clone()));
    actors.swap(0, 3);
    PreparedBattle::new(actors, prepared.resources.actions, 1)
}

#[test]
fn support_cursor_rebinds_on_input_and_resolves_the_heal_at_impact() -> Result<()> {
    let first = ActorId(0);
    let ally = ActorId(2);
    let caster = ActorId(3);
    let mut battle = support_cast()?.finish()?;
    let mut input = ControlInput::neutral(caster);
    input.assigned_arte = Some(BASE_TECHNIQUE);
    battle.step(input.into())?;
    input.assigned_arte = None;
    input.technique.held = true;
    // The fifth update advances the cast twice, but moves the cursor only once.
    battle.actors[caster.index()].haste = ActionRate::new(20, 5);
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
        lines.extend(incantations(&frame).map(|phase| (expected, phase)));
        let target = frame.actors[caster.index()].cast_target;
        assert_eq!(target, portrait(expected, eligible));
    }
    // The initial self chant plays once on its own clock, even after retargeting.
    assert_eq!(lines, [(ally, CastPhase::SelfIncantation)]);
    let check_heal = |mut battle: Battle, recipient: ActorId| -> Result<()> {
        let hp = battle.actor(recipient)?.hp;
        let mut responses = Vec::new();
        for _ in 0..10 {
            for cue in battle.idle()?.cues {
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
        assert_eq!(battle.target(caster), Some(TARGET));
        Ok(())
    };
    // Selecting the fallen ally chose the caster. Revival updates the marker,
    // but only a fresh stick edge changes the spell's recipient.
    tests::revive(&mut battle, ally, 1, &mut Vec::new())?;
    assert_eq!(selected(&battle, caster), portrait(ally, true));
    check_heal(battle.clone(), caster)?;
    battle.set_control_mode(caster, SemiAuto)?;
    for step in [1, -1] {
        input.cast_target_step = step;
        battle.step(input.into())?;
    }
    check_heal(battle.clone(), ally)?;
    // Reordering moves the portraits underneath the cursor. A stationary
    // cursor preserves the recipient selected on the previous edge.
    let mut reordered = battle.clone();
    reordered.reorder_party(&[caster, ally, first])?;
    assert_eq!(selected(&reordered, caster), portrait(first, true));
    check_heal(reordered.clone(), ally)?;
    // A heal aimed at an ally who subsequently falls uses the spell's normal
    // fallback to the first living ally when its recovery pulse executes.
    for (mut battle, fallback, expected) in [
        (battle, first, portrait(ally, false)),
        (reordered, caster, portrait(first, true)),
    ] {
        fall(&mut battle, ally);
        assert_eq!(selected(&battle, caster), expected);
        check_heal(battle.clone(), fallback)?;
        // The recipient can recover after dispatch but before the heal lands.
        assert!(released(&battle.idle()?, caster).is_some());
        step_idle(&mut battle, 2)?;
        tests::revive(&mut battle, ally, 1, &mut Vec::new())?;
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
        .trained(caster, &[65], &[(65, 50), (66, 0)])?
        .finish()?;
    assert!(!battle.queue_technique_target(caster, CAST, ally)?);
    battle.step(action_input(caster, ALTERNATE, TARGET))?;
    let frame = shift(&mut battle, caster, -1)?;
    let target = frame.actors[caster.index()].cast_target;
    assert_eq!(target, portrait(ally, true));
    step_idle(&mut battle, 10)?;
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
        let spell = release_definition(&mut prepared);
        spell.transition_ticks = 1;
        spell.origin = SpellOrigin::SceneFixed { position: [0.; 3] };
        let haste = RecoveryBenefit::Haste {
            percent: 20,
            updates: 180,
        };
        spell.recovery = vec![
            recovery(3, LivingAllies, group),
            recovery(5, SceneTarget, haste),
        ];
        let mut battle = prepared.finish()?;
        assert!(battle.technique_target_eligible(caster, CAST, selected));
        battle.step(action_input(caster, CAST, selected))?;
        step_idle(&mut battle, 12)?;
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
    cast_traits(&mut prepared, caster).revives = true;
    let spell = release_definition(&mut prepared);
    spell.transition_ticks = 1;
    spell.origin = SpellOrigin::SceneGround { toward_caster: 0. };
    // The caster's heal comes first, but resurrection selects the scene target.
    spell.recovery[0].targets = Caster;
    let revive = RecoveryBenefit::Resurrect { percent: 30 };
    spell.recovery.push(recovery(5, SceneTarget, revive));
    let mut battle = prepared.finish()?;
    battle.enter_petrified(selected, &mut Vec::new());
    battle.step(action_input(caster, CAST, fallen))?;
    let frame = shift(&mut battle, caster, 1)?;
    assert_eq!(incantations(&frame).next(), Some(CastPhase::Incantation));
    let target = frame.actors[caster.index()].cast_target;
    assert_eq!(target, portrait(selected, true));
    step_idle(&mut battle, 7)?;
    let volley = battle.volleys.values().next().unwrap();
    assert_eq!(volley.recovery_target, selected);
    assert_eq!(volley.target, fallen);
    // The selected ally falls after the scene has found a different body.
    fall(&mut battle, selected);
    step_idle(&mut battle, 5)?;
    assert_eq!(battle.actor(fallen)?.hp, 30);
    assert_eq!(battle.actor(selected)?.hp, 0);
    assert_eq!(battle.actor(caster)?.hp, 80);
    Ok(())
}

#[test]
fn only_recovery_aimed_at_the_selected_actor_can_enable_a_fallen_target() -> Result<()> {
    use crate::RecoveryTargets::{Area, OpponentArea};
    let nearby = Area {
        radius: 10.,
        inclusive: true,
    };
    let opponents = OpponentArea {
        radius: 10.,
        inclusive: true,
    };
    use crate::TechniqueTarget::{Ally, Enemy};
    let caster = ActorId(3);
    for (aim, pulse, eligible) in [
        (Enemy, Caster, false),
        (Enemy, LivingAllies, false),
        (Enemy, OpponentTarget, true),
        (Ally, Caster, false),
        (Ally, SceneTarget, true),
        (Ally, nearby, false),
        (Enemy, opponents, false),
    ] {
        let mut prepared = support_cast()?;
        cast_traits(&mut prepared, caster).target = aim;
        let spell = release_definition(&mut prepared);
        spell.origin = SpellOrigin::SceneCasterRoot;
        spell.recovery[0] = recovery(5, pulse, RecoveryBenefit::Revive { fallen_hp: 30 });
        let mut battle = prepared.finish()?;
        let target = if aim == Enemy { TARGET } else { ActorId(0) };
        battle.actors[caster.index()].position = [0.; 3];
        battle.actors[target.index()].position = [100., 0., 0.];
        assert!(battle.technique_target_eligible(caster, CAST, target));
        fall(&mut battle, target);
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
    let (issuer, fallen, caster) = (ActorId(0), TARGET, ActorId(3));
    let mut prepared = support_cast()?;
    prepared.actors[caster.index()].control = Auto;
    cast_traits(&mut prepared, caster).target = TechniqueTarget::Enemy;
    let cast = casting_definition(&mut prepared);
    // Pay for the cast and clear its queue before the actual release.
    cast.release_pose = CastReleasePose::Anticipated {
        release: None,
        release_loop_start: 0.,
    };
    Arc::make_mut(&mut cast.release).recovery[0] =
        recovery(5, OpponentTarget, RecoveryBenefit::Revive { fallen_hp: 30 });
    let mut battle = with_extra_enemy(prepared)?;
    fall(&mut battle, fallen);
    let live = battle.select_target_step(issuer, None, 0);
    assert_eq!(live, Some(ActorId(4)));
    let target = battle.select_command_target(issuer, caster, BASE_TECHNIQUE, live, 1)?;
    assert_eq!(target, Some(fallen));
    assert_eq!(battle.snapshot().targets[issuer.index()], Some(fallen));
    battle.clear_command_target();
    assert!(battle.queue_technique_target_from(caster, CAST, fallen, issuer)?);
    assert!(battle.request_queued_technique(caster, &mut Vec::new())?);
    step_idle(&mut battle, 20)?;
    assert_eq!(battle.pending_technique(caster), None);
    assert_eq!(battle.actor(fallen)?.hp, 30);
    Ok(())
}

#[test]
fn a_later_cure_keeps_a_petrified_ally_selected_through_release() -> Result<()> {
    let caster = ActorId(3);
    let ally = ActorId(0);
    let mut prepared = support_cast()?;
    let spell = release_definition(&mut prepared);
    spell.origin = SpellOrigin::GroundAtRelease { toward_caster: 0. };
    spell
        .recovery
        .push(recovery(8, Target, RecoveryBenefit::Cleanse));
    let mut battle = prepared.finish()?;
    battle.enter_petrified(ally, &mut Vec::new());
    assert!(battle.technique_target_eligible(caster, CAST, ally));
    battle.step(action_input(caster, CAST, ally))?;
    step_idle(&mut battle, 14)?;
    assert_eq!(battle.volleys.values().next().unwrap().target, ally);
    // The first heal still finds a living recipient before the cure lands.
    assert_eq!(battle.actor(caster)?.hp, 80);
    assert!(battle.actor(ally)?.available());
    Ok(())
}

#[test]
fn caster_recovery_does_not_redirect_the_arte() -> Result<()> {
    use crate::TechniqueTarget::{Ally, Enemy, SelfTarget};
    let caster = CASTER;
    let enemy = TARGET;
    let ally = ActorId(2);
    for (aim, target) in [(Enemy, enemy), (Ally, ally), (SelfTarget, caster)] {
        let mut prepared = delay::controlled_prepared(Manual, 1, CASTER_TP);
        prepared.actors[enemy.index()].position[0] = 50.;
        prepared.actors[ally.index()].position[0] = -50.;
        let caps = cast_traits(&mut prepared, caster);
        caps.target = aim;
        caps.offensive = aim == Enemy;
        let spell = release_definition(&mut prepared);
        spell.origin = SpellOrigin::GroundAtRelease { toward_caster: 0. };
        spell.recovery.push(recovery(1, Caster, heal(20)));
        let mut battle = prepared.finish()?;
        battle.step(action_input(caster, CAST, target))?;
        step_idle(&mut battle, 3)?;
        let volley = battle.volleys.values().next().unwrap();
        assert_eq!(volley.target, target, "{aim:?}");
        assert_eq!(volley.origin, Some(battle.actor(target)?.position));
        let shot = battle.projectiles.values().next().unwrap();
        assert_eq!(shot.frame.target, target);
        assert_eq!(battle.actor(caster)?.hp, 70);
        assert_eq!(battle.actor(ally)?.hp, 50);
        assert_eq!(battle.actor(enemy)?.hp, 50);
    }
    Ok(())
}

#[test]
fn ordinary_and_stored_casts_keep_support_and_opponent_targets_without_repaying() -> Result<()> {
    for (stored, support) in [(false, false), (true, false), (false, true), (true, true)] {
        let mut prepared = spell_charge::charged_prepared(Manual, 0);
        if support {
            let release = release_definition(&mut prepared);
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
            cast_traits(&mut prepared, CASTER).target = TechniqueTarget::Ally;
        }
        let mut battle = prepared.finish().unwrap();
        let initial_tp = battle.actors[0].tp;
        let cost = battle.prepared.actions.entries[0].tp_cost;
        if stored {
            spell_charge::store(&mut battle);
        } else {
            // The admission target deliberately differs from the current opponent.
            battle.step(action_input(CASTER, CAST, ActorId(2))).unwrap();
            if support {
                let ally = ActorId(2);
                assert_eq!(battle.runtime[0].support_target, ally);
                fall(&mut battle, ally);
                let mut input = ControlInput::neutral(CASTER);
                input.technique.held = true;
                input.cast_target_step = 1;
                let frame = battle.play(Hold(input.into(), 2))?;
                assert_eq!(frame.actors[0].cast_target, portrait(ally, true));
            }
        }
        battle.runtime[0].target = TARGET;
        if stored {
            battle.runtime[0].support_target = ActorId(2);
        }
        let first = if stored {
            spell_charge::enter_recovery(&mut battle)
        } else {
            battle.idle().unwrap()
        };
        let resident = released(&first, CASTER).unwrap_or_else(|| {
            let frame = battle
                .idle_until(79, |_, frame| released(frame, CASTER).is_some())
                .unwrap();
            released(&frame, CASTER).unwrap()
        });
        assert_cast_use(&battle, initial_tp - cost, 50);
        let expected = if support { ActorId(2) } else { TARGET };
        assert_eq!(
            battle.volleys[&resident].target, expected,
            "stored={stored}, support={support}"
        );
        assert_eq!(battle.actors[0].stored_spell, None);
        if support && !stored {
            // Charge is already in flight when its selected ally revives.
            battle.play(Wait(2))?;
            tests::revive(&mut battle, ActorId(2), 1, &mut vec![])?;
        }
        let unchanged = (None, initial_tp - cost, Some(50));
        battle.trace(repeat_n((Tick, unchanged), 8), |b, f| {
            (
                released(f, CASTER),
                b.actors[0].tp,
                b.technique_uses(CASTER, BASE_TECHNIQUE),
            )
        })?;
        if support {
            assert_eq!(battle.actors[2].tp, 15);
        }
    }
    Ok(())
}

#[test]
fn special_guard_can_cancel_the_retargeted_partys_unfinished_cast() -> Result<()> {
    let mut prepared = spell_charge::charged_prepared(Manual, 0);
    casting_definition(&mut prepared).duration_override = Some(30);
    casting_definition(&mut prepared).threat = Some(crate::CastingThreat {
        offensive: true,
        element: Some(crate::Element::Water),
    });
    prepared.actors[2].side = Side::Enemy;
    prepared.actors[2].control = Control::Enemy;
    let mut enemy_cast = prepared.resources.actions[CAST].as_ref().clone();
    cast_mut(&mut enemy_cast).duration_override = Some(1);
    assert_eq!(prepared.resources.actions.insert(enemy_cast), LEARNED);
    prepared.resources.actor_setup[2] = Default::default();
    assign_action(&mut prepared, 2, LEARNED);
    prepared.resources.actor_setup[0].spell_charge = None;
    prepared.targets[0] = ActorId(2);

    let mut guard = tests::action(0);
    tests::attack_mut(&mut guard).events = vec![(0, crate::AttackEvent::SpecialGuard)];
    let guard = prepared.resources.actions.insert(guard);
    let mut members = vec![];
    for actor in [ActorId(0), TARGET] {
        let owner = &mut prepared.actors[actor.index()];
        owner.side = Side::Party;
        owner.control = Auto;
        let setup = &mut prepared.resources.actor_setup[actor.index()];
        setup.special_guard = Some(guard);
        let mut technique = tests::technique(guard, 34);
        technique.player_range = [0.; 2];
        technique.ai_range = [0.; 2];
        technique.capabilities.target = TechniqueTarget::SelfTarget;
        setup.techniques.push(technique);
        members.push(counted_techniques(actor, &[34, 66], &[]));
    }
    prepared.actors[1].tp = 47;
    prepared.actors[1].equipment.max_tp = 100;
    prepared.resources.actor_setup[1]
        .techniques
        .push(casting_technique(CAST, 66));
    let mut battle = prepared
        .with_technique_learning_members(members)?
        .finish()?;
    let tp = battle.actors[2].tp;
    let cost = battle.prepared.actions.entries[0].tp_cost;
    battle.step(BattleInput {
        actions: vec![action_request(2, LEARNED, 0), action_request(1, CAST, 2)],
        ..Default::default()
    })?;
    battle.runtime[2].target = TARGET;
    let mut resident = None;
    let mut threatened = false;
    for _ in 0..80 {
        let frame = battle.idle().unwrap();
        if let Some(action) = released(&frame, ActorId(2)) {
            assert_eq!(battle.volleys[&action].target, TARGET);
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
            .casting_remaining(TARGET)
            .is_some_and(|left| left > 0)
    );
    battle.idle()?;
    assert_eq!(battle.casting_remaining(TARGET), None);
    assert_eq!(battle.actors[1].tp, 47);
    assert_eq!(battle.activity(TARGET), Recovering);
    Ok(())
}
