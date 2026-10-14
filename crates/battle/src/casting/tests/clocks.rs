use super::*;
use crate::CastingTraits;
use crate::conditions::{Condition, ConditionSet};

#[test]
fn enemy_cutin_pauses_and_resumes_an_auto_chant_and_released_spell() -> Result<()> {
    use crate::AttackEvent;
    let mut prepared = prepared_cast(Auto, 10, CASTER_TP);
    let enemy = TARGET;
    let mut attack = tests::action(20);
    tests::attack_mut(&mut attack).events = vec![
        (
            0,
            AttackEvent::ActionScene {
                party_protection: 20,
            },
        ),
        (
            0,
            AttackEvent::Cutin {
                scene: crate::ArteScene::Skill(153),
                image: 1,
                duration: 44,
                hold_ticks: 3,
            },
        ),
    ];
    let action = prepared.resources.actions.insert(attack);
    assign_action(&mut prepared, enemy.index(), action);
    let mut battle = prepared.finish()?;
    let caster = CASTER;
    battle.dispatch_spell(caster, CAST, SpellSlot::Secondary, None, &mut vec![])?;
    start_cast(&mut battle);
    let entered = battle.step(action_input(enemy, action, caster))?;
    let remaining = cast_remaining(&battle);
    battle.actors[0].haste = ActionRate::new(100, 10);
    for _ in 0..3 {
        let frame = battle.idle()?;
        assert_eq!(frame.clock, BattleClock::TimedHold);
        assert_eq!(cast_remaining(&battle), remaining);
        assert_eq!(frame.actions, entered.actions);
        assert_eq!(battle.actors[0].haste.remaining(), 10);
    }
    battle.idle()?;
    assert_eq!(battle.scene_owners().next(), Some(enemy));
    assert_eq!(cast_remaining(&battle), remaining - 2);
    assert_eq!(battle.volleys.values().next().unwrap().age, 2);
    Ok(())
}

#[test]
fn haste_release_visits_new_spells_without_repeating_the_world_update() -> Result<()> {
    let mut prepared = prepared_cast(Manual, 1, CASTER_TP);
    casting_definition(&mut prepared).release_pose = CastReleasePose::Authored(None);
    let mut battle = prepared.finish()?;
    let target = Arc::new(model_definition(7, [(0, 10.)]));
    battle.set_models(models(battle.actors(), [None, Some(target)])?);
    battle.dispatch_spell(CASTER, CAST, SpellSlot::Secondary, None, &mut vec![])?;
    battle.play(BEGIN)?;

    // The ordinary visit finishes chanting. Haste releases on the extra visit.
    battle.actors[0].haste = ActionRate::new(100, 1);
    battle.actors[1].movement.vertical = 4.;
    let mut frame = battle.idle()?;
    battle.advance_models(&mut frame, BattleClock::Running, true)?;
    assert!(frame.actors[1].position[1] > 0.);
    assert_eq!(frame.models[0].world[3][1], 0.);
    let ages: Vec<_> = battle.volleys.values().map(|volley| volley.age).collect();
    assert_eq!(ages, [2, 1]);
    Ok(())
}

#[test]
fn casting_modifiers_apply_once_at_entry() {
    use Side::{Enemy, Party};
    let plain = CastingTraits::default();
    let speed_cast = CastingTraits {
        speed_cast: true,
        ..plain
    };
    let angel_song = CastingTraits {
        angel_song: true,
        ..plain
    };
    let reprise = CastingTraits {
        reprise: true,
        ..plain
    };
    for fixed_timing in [false, true] {
        for (side, traits, previous, overlimit, speed, expected) in [
            (Party, speed_cast, None, false, false, 100),
            (Party, angel_song, None, false, false, 80),
            (Party, reprise, Some(CAST), false, false, 80),
            (Party, reprise, Some(ALTERNATE), false, false, 120),
            (Party, plain, None, true, false, 80),
            (Enemy, plain, None, true, false, 80),
            (Enemy, plain, None, false, true, 110),
        ] {
            let mut prepared = prepared_cast(Manual, 120, CASTER_TP);
            let definition = casting_definition(&mut prepared);
            definition.duration_override = None;
            definition.profile_ticks = 80;
            definition.fixed_timing = fixed_timing;
            let expected = if fixed_timing { 120 } else { expected };
            definition.spell_ticks = 40;
            prepared.actors[0].side = side;
            if side == Side::Enemy {
                prepared.actors[0].control = Control::Enemy;
                prepared.actors[1].side = Side::Party;
                prepared.actors[1].control = Auto;
                prepared.resources.actor_setup[0].techniques.clear();
                assign_action(&mut prepared, 0, CAST);
            }
            prepared.resources.actor_setup[0].overlimit_gain = 1;
            let owner = &mut prepared.actors[0];
            owner.equipment.casting = traits;
            owner.casting_state.previous_spell = previous;
            owner.conditions = crate::conditions::Conditions::new(crate::conditions::Layers {
                intrinsic: if speed {
                    ConditionSet::of(&[Condition::CastingSpeed])
                } else {
                    ConditionSet::EMPTY
                },
                ..Default::default()
            });
            if overlimit {
                owner.overlimit = OverLimit::active(100).unwrap();
            }
            let mut battle = prepared.finish().unwrap();
            assert_eq!(battle.actors[0].casting_state.power_percent, 0);
            battle.play(BEGIN).unwrap();
            assert_eq!(battle.actors[0].casting_state.power_percent, 100);
            assert_eq!(cast_remaining(&battle), expected);
            let owner = &mut battle.actors[0];
            owner.equipment.casting = Default::default();
            owner.overlimit = OverLimit::new(0).unwrap();
            owner.conditions.reload_layers(Default::default());
            battle.idle().unwrap();
            assert_eq!(cast_remaining(&battle), expected - 1);
        }
    }
}

#[test]
fn chant_modifiers_change_only_the_fresh_cast_clock() -> Result<()> {
    for (condition, expected) in [(Condition::ShortChant, 80), (Condition::LongChant, 120)] {
        let mut battle = prepared_cast(Manual, 100, CASTER_TP).finish()?;
        battle.actors[0]
            .conditions
            .apply_stat_condition(condition, 20, 10, false);
        battle.play(BEGIN)?;
        assert_eq!(cast_remaining(&battle), expected);
        step_idle(&mut battle, 11)?;
        assert!(!battle.actors[0].conditions.effective().contains(condition));
        assert_eq!(cast_remaining(&battle), expected - 11);
    }
    Ok(())
}

#[test]
fn duration_accepts_full_tick_range_and_has_a_one_tick_minimum() {
    for duration in [0, 32780, u32::MAX] {
        let mut prepared = prepared_cast(Manual, 0, CASTER_TP);
        casting_definition(&mut prepared).duration_override = Some(duration);
        let mut battle = prepared.finish().unwrap();
        let expected = duration.max(1);
        start_cast(&mut battle);
        battle.idle().unwrap();
        assert_eq!(cast_remaining(&battle), expected);
    }
}

#[test]
fn rhythm_uses_the_casters_physical_input_channel() {
    let mut battle = delay::controlled(Manual, 20);
    battle.actors[0].equipment.casting.rhythm = true;
    battle.actors[0].control_slot = crate::ControllerPort::Two;
    start_cast(&mut battle);
    battle.idle().unwrap();
    let mut wrong_channel = ControlInput::neutral(ActorId(2));
    wrong_channel.attack.pressed = true;
    battle.step(wrong_channel.into()).unwrap();
    let mut own = ControlInput::neutral(CASTER);
    own.attack.pressed = true;
    own.attack.held = true;
    let before = cast_remaining(&battle);
    battle.step(own.into()).unwrap();
    let mut held = own;
    held.attack.pressed = false;
    battle.step(held.into()).unwrap();
    assert_eq!(cast_remaining(&battle), before - 2);
    battle.idle().unwrap();
    battle.step(own.into()).unwrap();
    assert_eq!(cast_remaining(&battle), before - 5);
}

#[test]
fn leaving_combat_cancels_chanting_without_release_or_payment() {
    let mut battle = delay::controlled(Manual, 100);
    start_cast(&mut battle);
    battle.idle().unwrap();
    let tp = battle.actors[0].tp;
    battle.terminal.result = Some(crate::BattleResult::Victory);
    let cues = battle.idle().unwrap().cues;
    assert_eq!(battle.activity(CASTER), Recovering);
    assert_eq!(battle.actors[0].tp, tp);
    assert_cue!(not cues, Cue::Released { .. });
}

#[test]
fn spell_save_resumes_interrupted_progress_without_early_payment() {
    let mut battle = delay::controlled(Manual, 20);
    battle.actors[0].equipment.casting.spell_save = true;
    let id = start_cast(&mut battle);
    step_idle(&mut battle, 4).unwrap();
    let remaining = battle.casting_remaining(CASTER).unwrap();
    let tp = battle.actors[0].tp;
    let frame = battle.step_interrupt(id).unwrap();
    assert!(frame.cues.contains(&Cue::Interrupted { action: id }));
    assert_eq!(battle.casting_remaining(CASTER), None);
    assert_eq!(battle.actors[0].tp, tp);
    battle.actors[0].equipment.casting.quick = true;
    battle.actors[0].equipment.casting.random = true;
    let random = battle.random_state();
    start_cast(&mut battle);
    battle.idle().unwrap();
    assert_eq!(battle.casting_remaining(CASTER), Some(remaining));
    assert_eq!(
        battle.random_state(),
        random,
        "resuming preserves the committed clock"
    );
}
