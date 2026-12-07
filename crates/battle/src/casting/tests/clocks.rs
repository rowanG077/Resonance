use super::*;
use crate::CastingTraits;
use crate::conditions::{Condition, ConditionSet};
use resonance_content::battle_action::Command as Op;
use resonance_content::observe;

#[test]
fn enemy_cutin_pauses_and_resumes_an_auto_chant_and_released_spell() -> Result<()> {
    use crate::AttackEvent;
    let mut prepared = prepared_cast(Auto, 10, CASTER_TP);
    let enemy = TARGET;
    let scene = AttackEvent::Command(Op::ActionScene {
        party_protection: 20,
    });
    let cutin = AttackEvent::Cutin {
        scene: crate::ArteScene::Skill(153),
        image: 1,
        duration: 44,
        hold_ticks: 3,
    };
    let attack = crate::ActionDefinition::timeline(20, 0, [(0, scene), (0, cutin)]);
    let action = prepared.bind_action(enemy, attack);
    let mut battle = prepared.finish()?;
    let caster = CASTER;
    battle.dispatch_spell(caster, CAST, SpellSlot::Secondary, None, &mut vec![])?;
    start_cast(&mut battle);
    let entered = battle.step(enemy.request(action, caster).into())?;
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
    let frame = battle.model_step(Tick, true)?;
    observe!(frame.actors[1].position[1] > 0., frame.models[0].world[3][1] => 0.);
    let ages: Vec<_> = battle.volleys.values().map(|volley| volley.age).collect();
    assert_eq!(ages, [2, 1]);
    Ok(())
}

#[test]
fn casting_modifiers_apply_once_at_entry() {
    use Side::{Enemy, Party};
    use resonance_content::menu_data::ex_effect::{ANGEL_SONG, REPRISE, SPEED_CAST};
    for fixed_timing in [false, true] {
        for (side, skill, previous, overlimit, speed, expected) in [
            (Party, Some(SPEED_CAST), None, false, false, 100),
            (Party, Some(ANGEL_SONG), None, false, false, 80),
            (Party, Some(REPRISE), Some(CAST), false, false, 80),
            (Party, Some(REPRISE), Some(ALTERNATE), false, false, 120),
            (Party, None, None, true, false, 80),
            (Enemy, None, None, true, false, 80),
            (Enemy, None, None, false, true, 110),
        ] {
            let mut prepared = prepared_cast(Manual, 120, CASTER_TP);
            let definition = casting_definition(&mut prepared);
            definition.duration_override = None;
            definition.profile_ticks = 80;
            definition.fixed_timing = fixed_timing;
            let expected = if fixed_timing { 120 } else { expected };
            definition.spell_ticks = 40;
            if side == Side::Enemy {
                enemy_caster(&mut prepared);
                prepared.actors[1].control = Auto;
            }
            prepared.resources.actor_setup[0].overlimit_gain = 1;
            let owner = &mut prepared.actors[0];
            owner.equipment.casting = CastingTraits::from_skills(|effect| Some(effect) == skill);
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

commands! {
    chant_modifiers_change_only_the_fresh_cast_clock(
        b[CASTER] = prepared_cast(Manual, 100, CASTER_TP).finish()?;
        (condition, expected) in [(Condition::ShortChant, 80), (Condition::LongChant, 120)]
    ) {
        {
            b.actors[CASTER].conditions.apply_stat_condition(condition, 20, 10, false);
        } BEGIN => [cast_remaining(b) => expected];
        Wait(11) [owner] => [
            !owner.conditions.effective().contains(condition), cast_remaining(b) => expected - 11,
        ];
    }

    duration_accepts_full_tick_range_and_has_a_one_tick_minimum(
        b = {
            let mut prepared = prepared_cast(Manual, 0, CASTER_TP);
            casting_definition(&mut prepared).duration_override = Some(duration);
            prepared.finish()?
        };
        duration in [0, 32780, u32::MAX]
    ) {
        { start_cast(b); } Tick => [cast_remaining(b) => duration.max(1)];
    }
}

resonance_content::scenarios! {
    setup { let mut battle = delay::controlled(Manual, 20); }

    rhythm_uses_the_casters_physical_input_channel {
        battle.actors[0].equipment.casting.rhythm = true;
        battle.actors[0].control_slot = crate::ControllerPort::Two;
        start_cast(&mut battle);
        battle.idle()?;
        let mut wrong_channel = ControlInput::neutral(ActorId(2));
        wrong_channel.attack.pressed = true;
        battle.step(wrong_channel.into()).unwrap();
        let before = cast_remaining(&battle);
        battle.play(Attack(true)).unwrap();
        battle.play(Attack(false)).unwrap();
        assert_eq!(cast_remaining(&battle), before - 2);
        battle.idle()?;
        battle.play(Attack(true)).unwrap();
    } => [cast_remaining(&battle) => before - 5];

    spell_save_resumes_interrupted_progress_without_early_payment {
        battle.actors[0].equipment.casting.spell_save = true;
        let id = start_cast(&mut battle);
        battle.play(Wait(4)).unwrap();
        let remaining = battle.casting_remaining(CASTER).unwrap();
        let tp = battle.actors[0].tp;
        let frame = battle.play(Interrupt(id)).unwrap();
        assert!(frame.cues.contains(&Cue::Interrupted { action: id }));
        assert_eq!(battle.casting_remaining(CASTER), None);
        assert_eq!(battle.actors[0].tp, tp);
        battle.actors[0].equipment.casting.quick = true;
        battle.actors[0].equipment.casting.random = true;
        let random = battle.random_state();
        start_cast(&mut battle);
        battle.idle()?;
        assert_eq!(battle.casting_remaining(CASTER), Some(remaining));
        assert_eq!(
            battle.random_state(),
            random,
            "resuming preserves the committed clock"
        );
    }
}

#[test]
fn leaving_combat_cancels_chanting_without_release_or_payment() {
    let mut battle = delay::controlled(Manual, 100);
    start_cast(&mut battle);
    battle.idle().unwrap();
    let tp = battle.actors[0].tp;
    battle.terminal.result = Some(crate::BattleResult::Victory);
    let cues = battle.idle().unwrap().cues;
    observe!(battle.activity(CASTER) => Recovering, battle.actors[0].tp => tp);
    assert_cue!(not cues, Cue::Released { .. });
}
