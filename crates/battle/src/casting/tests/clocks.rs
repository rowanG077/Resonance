use super::*;
use crate::conditions::{Condition, ConditionSet};
use Side::{Enemy, Party};
use resonance_content::battle_action::Command as Op;
use resonance_content::menu_data::ExEffect::{AngelSong, Reprise, SpeedCast};

scenarios! {
    enemy_cutin_pauses_and_resumes_an_auto_chant_and_released_spell(
        @owned mut setup = prepared_cast(Auto, 10, CASTER_TP)
    ) {
        {
            use crate::AttackEvent::{Command, Cutin};
            let scene = Command(Op::ActionScene { party_protection: 20 });
            let cutin = Cutin {
                scene: crate::ArteScene::Skill(153), image: 1, duration: 44, hold_ticks: 3,
            };
            let attack = crate::ActionDefinition::timeline(20, 0, [(0, scene), (0, cutin)]);
            let key = setup.bind_action(TARGET, attack);
            let mut b = setup.finish()?;
            b.dispatch_spell(CASTER, CAST, SpellSlot::Secondary, None)?;
            start_cast(&mut b);
            let entered = b.play(TARGET.request(key, CASTER))?;
            let remaining = cast_remaining(&b);
            b.actors[CASTER].haste = ActionRate::new(100, 10);
            let held = (BattleClock::TimedHold, remaining, entered.actions, 10);
            b.trace(repeat_n((Tick, held), 3), |b, f| {
                (f.clock, cast_remaining(b), f.actions.clone(), b.actors[CASTER].haste.remaining())
            })?;
            b.idle()?;
        } => [
            b.scene_owners().next() => Some(TARGET), cast_remaining(&b) => remaining - 2,
            b.first_volley().age => 2,
        ];
    }

    haste_release_visits_new_spells_without_repeating_the_world_update(
        @owned mut setup = prepared_cast(Manual, 1, CASTER_TP)
    ) {
        {
            casting_definition(&mut setup).release_pose = CastReleasePose::Authored(None);
            let mut b = setup.finish()?;
            b.show_models([(TARGET, model_definition(7, [(0, 10.)]))])?;
            b.dispatch_spell(CASTER, CAST, SpellSlot::Secondary, None)?;
            b.play(BEGIN)?;
            // The ordinary visit finishes chanting. Haste releases on the extra visit.
            b.actors[CASTER].haste = ActionRate::new(100, 1);
            b.actors[TARGET].movement.vertical = 4.;
            let frame = b.model_step(Tick, true)?;
            let ages: Vec<_> = b.volleys.values().map(|volley| volley.age).collect();
        } => [
            frame.actors[TARGET].position[1] > 0., frame.models[0].world[3][1] => 0.,
            ages => [2, 1],
        ];
    }
}

commands! {
    casting_modifiers_apply_once_at_entry(
        b[CASTER] = {
            let mut setup = prepared_cast(Manual, 120, CASTER_TP);
            let cast = casting_definition(&mut setup);
            cast.duration_override = None;
            cast.profile_ticks = 80;
            cast.spell_ticks = 40;
            cast.fixed_timing = fixed;
            if side == Enemy {
                enemy_caster(&mut setup);
                setup.actors[TARGET].control = Auto;
            }
            setup.resources.actor_setup[CASTER].overlimit_gain = 1;
            let owner = &mut setup.actors[CASTER];
            owner.equipment.ex = skill.into_iter().collect();
            owner.casting_state.previous_spell = previous;
            owner.conditions = crate::conditions::Conditions::from_intrinsic(if speed {
                    Condition::CastingSpeed.into()
                } else {
                    ConditionSet::EMPTY
                });
            if overlimit { owner.overlimit = OverLimit::active(100)?; }
            setup.finish()?
        };
        (fixed, (side, skill, previous, overlimit, speed, adjusted)) in
        [false, true].into_iter().flat_map(|fixed| [
            (Party, Some(SpeedCast), None, false, false, 100),
            (Party, Some(AngelSong), None, false, false, 80),
            (Party, Some(Reprise), Some(CAST), false, false, 80),
            (Party, Some(Reprise), Some(ALTERNATE), false, false, 120),
            (Party, None, None, true, false, 80),
            (Enemy, None, None, true, false, 80),
            (Enemy, None, None, false, true, 110),
        ].map(|case| (fixed, case)))
    ) {
        { let expected = if fixed { 120 } else { adjusted }; }
        [owner] => [owner.casting_state.power_percent => 0];
        BEGIN [owner] => [owner.casting_state.power_percent => 100, cast_remaining(b) => expected];
        {
            let owner = &mut b.actors[CASTER];
            owner.equipment.ex = Default::default();
            owner.overlimit = OverLimit::new(0)?;
            owner.reload_layers(Default::default());
        } Tick => [cast_remaining(b) => expected - 1];
    }

    chant_modifiers_change_only_the_fresh_cast_clock(
        b[CASTER] = prepared_cast(Manual, 100, CASTER_TP).finish()?;
        (condition, expected) in [(Condition::ShortChant, 80), (Condition::LongChant, 120)]
    ) {
        {
            b.actors[CASTER].apply_test_stat(condition, 20, 10);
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

    rhythm_uses_the_casters_physical_input_channel(b[CASTER] = delay::controlled(Manual, 20)) {
        {
            b.actors[CASTER].equip_ex([Ex::Rhythm]);
            b.actors[CASTER].control_slot = crate::ControllerPort::Two;
            start_cast(b);
            let mut wrong = ControlInput::neutral(ActorId(2));
            wrong.attack.pressed = true;
            b.idle()?;
            b.play(wrong)?;
            let before = cast_remaining(b);
        } Attack(true), Attack(false) => [cast_remaining(b) => before - 2];
        Tick, Attack(true) => [cast_remaining(b) => before - 5];
    }

    spell_save_resumes_interrupted_progress_without_early_payment(
        b[CASTER] = delay::controlled(Manual, 20)
    ) {
        {
            b.actors[CASTER].equip_ex([Ex::SpellSave]);
            let id = start_cast(b);
            b.play(Wait(4))?;
            let remaining = cast_remaining(b);
            let tp = b.actors[CASTER].tp;
        } Interrupt(id) [owner] -> frame => [
            frame.cues.contains(&Cue::Interrupted { action: id }),
            b.casting_remaining(CASTER) => None, owner.tp => tp,
        ];
        {
            let ex = &mut b.actors[CASTER].equipment.ex;
            ex.insert(Ex::QuickCast);
            ex.insert(Ex::RandomCast);
            let random = b.random_state();
            start_cast(b);
        } Tick => [cast_remaining(b) => remaining, b.random_state() => random];
    }

    leaving_combat_cancels_chanting_without_release_or_payment(
        b[CASTER] = delay::controlled(Manual, 100)
    ) {
        {
            start_cast(b);
            b.idle()?;
            let tp = b.actors[CASTER].tp;
            b.terminal.result = Some(crate::BattleResult::Victory);
        } Tick [owner] -> frame => [
            b.activity(CASTER) => Recovering, owner.tp => tp, frame.release_count() => 0,
        ];
    }
}
