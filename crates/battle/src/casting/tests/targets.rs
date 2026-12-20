use super::*;
use crate::{
    CastTarget,
    RecoveryTargets::{Caster, LivingAllies, OpponentTarget, SceneTarget, Target},
    SpellOrigin,
};
use resonance_content::observe;

pub(super) fn fall(battle: &mut Battle, target: ActorId) {
    battle.actors[target].hp = 0;
    battle.enter_death(target);
}

// After the support roster is placed in HUD order the caster occupies slot 3.
const SUPPORT: ActorId = ActorId(3);
const FIRST: ActorId = ActorId(0);
const FALLEN: ActorId = ActorId(2);

fn shift(step: i8) -> ControlInput {
    let mut input = ControlInput::neutral(SUPPORT);
    input.cast_target_step = step;
    input
}

fn selected(battle: &Battle) -> Option<CastTarget> {
    battle.snapshot().actors[SUPPORT].cast_target
}

fn portrait(actor: ActorId, eligible: bool) -> Option<CastTarget> {
    Some(CastTarget { actor, eligible })
}

fn released(frame: &BattleFrame, actor: ActorId) -> Option<ActionId> {
    cue_values!(frame.cues, Cue::Released {action, actor: owner, ..} if *owner == actor => *action)
        .next()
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
    let partner = prepared.resources.actor_setup[2].clone();
    extend_roster(prepared, Side::Party, partner, Some(0))
}

#[test]
fn support_cursor_rebinds_on_input_and_resolves_the_heal_at_impact() -> Result<()> {
    let mut battle = support_cast()?.finish()?;
    let mut input = ControlInput::neutral(SUPPORT);
    input.assigned_arte = Some(BASE_TECHNIQUE);
    battle.step(input.into())?;
    input.assigned_arte = None;
    input.technique.held = true;
    // The fifth update advances the cast twice, but moves the cursor only once.
    battle.actors[SUPPORT].haste = ActionRate::new(20, 5);
    let mut lines = Vec::new();
    for (step, expected, eligible) in [
        (0, SUPPORT, true),
        (-1, FIRST, true),
        (-1, FALLEN, false),
        (-1, SUPPORT, true),
        (1, FALLEN, false),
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
        let target = frame.actors[SUPPORT].cast_target;
        assert_eq!(target, portrait(expected, eligible));
    }
    // The initial self chant plays once on its own clock, even after retargeting.
    assert_eq!(lines, [(FALLEN, CastPhase::SelfIncantation)]);
    let check_heal = |mut battle: Battle, recipient: ActorId| -> Result<()> {
        let hp = battle.actor(recipient)?.hp;
        let cues = battle.record([Wait(10)])?;
        let responses: Vec<_> = cue_values!(cues, Cue::AidReceived { actor } => *actor).collect();
        observe!(
            responses => (recipient != SUPPORT).then_some(recipient).as_slice(),
            battle.actor(recipient)?.hp => hp + 30,
            battle.snapshot().actors[SUPPORT].cast_target => None,
            battle.target(SUPPORT) => Some(TARGET),
        );
        Ok(())
    };
    // Selecting the fallen ally chose the caster. Revival updates the marker,
    // but only a fresh stick edge changes the spell's recipient.
    tests::revive(&mut battle, FALLEN, 1)?;
    assert_eq!(selected(&battle), portrait(FALLEN, true));
    check_heal(battle.clone(), SUPPORT)?;
    battle.set_control_mode(SUPPORT, SemiAuto)?;
    for step in [1, -1] {
        input.cast_target_step = step;
        battle.step(input.into())?;
    }
    check_heal(battle.clone(), FALLEN)?;
    // Reordering moves the portraits underneath the cursor. A stationary
    // cursor preserves the recipient selected on the previous edge.
    let mut reordered = battle.clone();
    reordered.reorder_party(&[SUPPORT, FALLEN, FIRST])?;
    assert_eq!(selected(&reordered), portrait(FIRST, true));
    check_heal(reordered.clone(), FALLEN)?;
    // A heal aimed at an ally who subsequently falls uses the spell's normal
    // fallback to the first living ally when its recovery pulse executes.
    for (mut battle, fallback, expected) in [
        (battle, FIRST, portrait(FALLEN, false)),
        (reordered, SUPPORT, portrait(FIRST, true)),
    ] {
        fall(&mut battle, FALLEN);
        assert_eq!(selected(&battle), expected);
        check_heal(battle.clone(), fallback)?;
        // The recipient can recover after dispatch but before the heal lands.
        assert!(released(&battle.idle()?, SUPPORT).is_some());
        battle.play(Wait(2))?;
        tests::revive(&mut battle, FALLEN, 1)?;
        check_heal(battle, FALLEN)?;
    }
    Ok(())
}

/// Configure one support spell against the same HUD roster. All variants
/// pass through ordinary preparation before any actor, menu or cast updates.
fn support_battle(configure: impl FnOnce(&mut crate::PreparedSpell)) -> Result<Battle> {
    let mut setup = support_cast()?;
    configure(release_definition(&mut setup));
    setup.finish()
}

const REVIVE: RecoveryBenefit = RecoveryBenefit::Revive { fallen_hp: 30 };

commands! {
    hidden_cast_replacement_can_target_an_ally_without_becoming_a_command(
        b[SUPPORT] = {
            let mut setup = support_cast()?;
            let owner = &mut setup.resources.actor_setup[SUPPORT];
            owner.techniques[0].capabilities.family = Some(crate::ArteFamily::Finisher);
            owner.cast_replacements.push(CastReplacement {
                input: ALTERNATE, output: CAST,
                required_uses: vec![(TechniqueId(65), 50)],
                trigger: CastReplacementTrigger::Chance { one_in: 1 },
            });
            setup.trained(SUPPORT, &[65], &[(65, 50), (66, 0)])?.finish()?
        }
    ) {
        => [!b.queue_technique_target(SUPPORT, CAST, FIRST)?];
        Start(SUPPORT.0, ALTERNATE.0, TARGET.0), shift(-1) -> _frame[shown] => [
            shown.cast_target => portrait(FIRST, true),
        ];
        Wait(10) [owner] => [
            b.actors[FIRST].hp => 80, owner.hp => 50,
            !b.technique_target_eligible(SUPPORT, CAST, FIRST),
        ];
    }

    group_recovery_keeps_the_selected_ally_for_the_next_pulse(
        b = support_battle(|spell| {
            spell.transition_ticks = 1;
            spell.origin = SpellOrigin::SceneFixed { position: [0.; 3] };
            spell.recovery = vec![
                recovery(3, LivingAllies, group),
                recovery(5, SceneTarget, RecoveryBenefit::Haste { percent: 20, updates: 180 }),
            ];
        })?;
        (group, selected, other) in [
            (RecoveryBenefit::Restore { percent: 25 }, FALLEN, FIRST),
            (RecoveryBenefit::Resurrect { percent: 25 }, FIRST, FALLEN),
        ]
    ) {
        => [b.technique_target_eligible(SUPPORT, CAST, selected)];
        Start(SUPPORT.0, CAST.0, selected.0), Wait(12) => [
            b.actors[FALLEN].hp => 25, b.actors[selected].haste.remaining() > 0,
            b.actors[other].haste.remaining() => 0,
        ];
    }

    resurrection_keeps_the_fallen_ally_chosen_when_its_scene_opens(
        b[SUPPORT] = {
            let mut setup = support_cast()?;
            cast_traits(&mut setup, SUPPORT).revives = true;
            let spell = release_definition(&mut setup);
            spell.transition_ticks = 1;
            spell.origin = SpellOrigin::SceneGround { toward_caster: 0. };
            // The caster's heal comes first, but resurrection selects the scene target.
            spell.recovery[0].targets = Caster;
            spell.recovery.push(recovery(5, SceneTarget, RecoveryBenefit::Resurrect { percent: 30 }));
            setup.finish()?
        }
    ) {
        { b.enter_petrified(FIRST); }
        Start(SUPPORT.0, CAST.0, FALLEN.0), shift(1) -> frame[shown] => [
            frame.cues.iter().find_map(incantation) => Some(CastPhase::Incantation),
            shown.cast_target => portrait(FIRST, true),
        ];
        Wait(7) => [b.first_volley().recovery_target => FIRST, b.first_volley().target => FALLEN];
        // The selected ally falls after the scene has found a different body.
        { fall(b, FIRST); } Wait(5) [caster] => [
            b.actors[FALLEN].hp => 30, b.actors[FIRST].hp => 0, caster.hp => 80,
        ];
    }

    a_later_cure_keeps_a_petrified_ally_selected_through_release(
        b[SUPPORT] = support_battle(|spell| {
            spell.origin = SpellOrigin::GroundAtRelease { toward_caster: 0. };
            spell.recovery.push(recovery(8, Target, crate::conditions::Cure::Ailments.into()));
        })?
    ) {
        { b.enter_petrified(FIRST); } => [b.technique_target_eligible(SUPPORT, CAST, FIRST)];
        // The first heal still finds a living recipient before the cure lands.
        Start(SUPPORT.0, CAST.0, FIRST.0), Wait(14) [caster] => [
            b.first_volley().target => FIRST, caster.hp => 80, b.actors[FIRST].available(),
        ];
    }

    explicit_opponent_revival_survives_selection_and_approach(
        b = {
            let mut setup = support_cast()?;
            setup.actors[SUPPORT].control = Auto;
            cast_traits(&mut setup, SUPPORT).target = TechniqueTarget::Enemy;
            // Pay for the cast and clear its queue before the actual release.
            let cast = casting_definition(&mut setup);
            cast.release_pose = CastReleasePose::Anticipated(None);
            Arc::make_mut(&mut cast.release).recovery[0] = recovery(5, OpponentTarget, REVIVE);
            with_extra_enemy(setup)?
        }
    ) {
        {
            fall(b, TARGET);
            let live = b.select_target_step(FIRST, None, 0);
        } => [live => Some(ActorId(4))];
        { let target = b.select_command_target(FIRST, SUPPORT, BASE_TECHNIQUE, live, 1)?; } => [
            target => Some(TARGET), b.snapshot().actors[FIRST].target => Some(TARGET),
        ];
        { b.clear_command_target(); } => [
            b.queue_technique_target_from(SUPPORT, CAST, TARGET, FIRST)?,
            b.request_queued_technique(SUPPORT)?,
        ];
        Wait(20) => [b.pending_technique(SUPPORT) => None, b.actors[TARGET].hp => 30];
    }
}

#[test]
fn only_recovery_aimed_at_the_selected_actor_can_enable_a_fallen_target() -> Result<()> {
    use crate::RecoveryTargets::{Area, OpponentArea};
    use crate::TechniqueTarget::{Ally, Enemy};
    let nearby = Area {
        radius: 10.,
        inclusive: true,
    };
    let opponents = OpponentArea {
        radius: 10.,
        inclusive: true,
    };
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
        cast_traits(&mut prepared, SUPPORT).target = aim;
        let spell = release_definition(&mut prepared);
        spell.origin = SpellOrigin::SceneCasterRoot;
        spell.recovery[0] = recovery(5, pulse, REVIVE);
        let mut battle = prepared.finish()?;
        let target = if aim == Enemy { TARGET } else { FIRST };
        battle.actors[SUPPORT].position = [0.; 3];
        battle.actors[target].position = [100., 0., 0.];
        assert!(battle.technique_target_eligible(SUPPORT, CAST, target));
        fall(&mut battle, target);
        assert_eq!(
            battle.technique_target_eligible(SUPPORT, CAST, target),
            eligible,
            "{aim:?} with {pulse:?}"
        );
    }
    Ok(())
}

resonance_content::scenarios! {
    setup { let mut prepared = spell_charge::charged_prepared(Manual, 0); }

    ordinary_and_stored_casts_keep_support_and_opponent_targets_without_repaying(
        (stored, support) in [(false, false), (true, false), (false, true), (true, true)]
    ) {
        if support {
            let release = release_definition(&mut prepared);
            release.projectiles.clear();
            release.policy = crate::SpellPolicy::TransferRecovery {
                appearance: crate::EffectAppearance::fixture(0, 1),
                apex: 120.,
                speed: 40.,
                benefit: RecoveryBenefit::Tp { amount: 15 },
            };
            prepared.actors[2].tp = 0;
            cast_traits(&mut prepared, CASTER).target = TechniqueTarget::Ally;
        }
        let mut battle = prepared.finish()?;
        let initial_tp = battle.actors[0].tp;
        let cost = battle.prepared.actions.entries[0].cost();
        if stored {
            spell_charge::store(&mut battle);
        } else {
            // The admission target deliberately differs from the current opponent.
            battle
                .step(CASTER.request(CAST, ActorId(2)).into())
                .unwrap();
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
        battle.actors[0].target = Some(TARGET);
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
        assert_eq!(battle.spell_account(), (initial_tp - cost, 50));
        let expected = if support { ActorId(2) } else { TARGET };
        assert_eq!(
            battle.volleys[&resident].target, expected,
            "stored={stored}, support={support}"
        );
        assert_eq!(battle.actors[0].stored_spell, None);
        if support && !stored {
            // Charge is already in flight when its selected ally revives.
            battle.play(Wait(2))?;
            tests::revive(&mut battle, ActorId(2), 1)?;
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

    special_guard_can_cancel_the_retargeted_partys_unfinished_cast {
        casting_definition(&mut prepared).duration_override = Some(30);
        casting_definition(&mut prepared).threat = Some(crate::CastingThreat {
            offensive: true,
            element: Some(crate::Element::Water),
        });
        prepared.actors[2].side = Side::Enemy;
        prepared.actors[2].control = Control::Enemy;
        let mut enemy_cast = prepared.resources.actions[CAST].clone();
        cast_mut(&mut enemy_cast).duration_override = Some(1);
        prepared.resources.actor_setup[2] = Default::default();
        assert_eq!(prepared.bind_action(ActorId(2), enemy_cast), LEARNED);
        prepared.resources.actor_setup[0].spell_charge = None;
        prepared.actors[0].target = Some(ActorId(2));

        let guard = crate::ActionDefinition::timeline(0, 0, [(0, crate::AttackEvent::SpecialGuard)]);
        let guard = prepared.resources.actions.insert(guard);
        for actor in [ActorId(0), TARGET] {
            let owner = &mut prepared.actors[actor];
            owner.side = Side::Party;
            owner.control = Auto;
            let setup = &mut prepared.resources.actor_setup[actor];
            setup.special_guard = Some(guard);
            let mut technique = tests::technique(guard, 34);
            technique.player_range = [0.; 2];
            technique.ai_range = [0.; 2];
            technique.capabilities.target = TechniqueTarget::SelfTarget;
            setup.techniques.push(technique);
            setup.repertoire = crate::learning::Repertoire::new(counted_techniques(&[34, 66], &[]));
        }
        prepared.actors[1].set_test_tp(47, 100);
        prepared.resources.actor_setup[1]
            .techniques
            .push(casting_technique(CAST, 66));
        let mut battle = prepared.finish()?;
        let tp = battle.actors[2].tp;
        let cost = battle.prepared.actions.entries[0].cost();
        battle.step(BattleInput {
            actions: vec![action_request(2, LEARNED, 0), action_request(1, CAST, 2)],
            ..Default::default()
        })?;
        battle.actors[2].target = Some(TARGET);
        let mut resident = None;
        let mut threatened = false;
        for _ in 0..80 {
            let frame = battle.idle()?;
            if let Some(action) = released(&frame, ActorId(2)) {
                observe!(battle.volleys[&action].target => TARGET, resident.replace(action).is_none());
                // Retargeting the caster leaves the released spell's target intact.
                battle.actors[2].target = Some(ActorId(0));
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
        observe!(
            battle.actors[2].tp => tp - cost,
            battle.casting_remaining(TARGET).is_some_and(|left| left > 0),
        );
        battle.idle()?;
    } => [
        battle.casting_remaining(TARGET) => None, battle.actors[1].tp => 47,
        battle.activity(TARGET) => Recovering,
    ];
}

commands! {
    caster_recovery_does_not_redirect_the_arte(
        b[CASTER] = {
            let mut setup = delay::controlled_prepared(Manual, 1, CASTER_TP);
            setup.actors[TARGET].position[0] = 50.;
            setup.actors[2].position[0] = -50.;
            let caps = cast_traits(&mut setup, CASTER);
            caps.target = aim;
            caps.offensive = aim == TechniqueTarget::Enemy;
            let spell = release_definition(&mut setup);
            spell.origin = SpellOrigin::GroundAtRelease { toward_caster: 0. };
            spell.recovery.push(recovery(1, Caster, heal(20)));
            setup.finish()?
        };
        (aim, target) in [
            (TechniqueTarget::Enemy, TARGET), (TechniqueTarget::Ally, ActorId(2)),
            (TechniqueTarget::SelfTarget, CASTER),
        ]
    ) {
        Start(CASTER.0, CAST.0, target.0), Wait(3) [caster] => [
            b.first_volley().target => target, b.first_volley().origin => Some(b.actors[target].position),
            b.projectiles.values().next().unwrap().frame.target => target,
            caster.hp => 70, b.actors[2].hp => 50, b.actors[TARGET].hp => 50,
        ];
    }
}
