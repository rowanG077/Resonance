use super::*;
use crate::{Control, GuardResult, HitProtection, Power, Protection};

fn prepared_controlled(enabled: bool, mode: Control) -> PreparedBattle {
    let mut prepared = super::prepared(0, true);
    prepared.actors[0].equipment.taunt_cancel = enabled;
    prepared.actors[0].control = mode;
    let mut policy = crate::tests::companion_profile([1; 3], [crate::PolicyLimits::default(); 8]);
    policy.initial_policy = [1; 3];
    prepared.resources.actor_setup[0].companion = Some(policy);
    prepared
}

fn controlled(enabled: bool, mode: Control) -> Battle {
    prepared_controlled(enabled, mode).finish().unwrap()
}

pub(super) fn guard() -> BattleInput {
    let mut held = ControlInput::neutral(PLAYER);
    held.guard.held = true;
    held.into()
}

fn enter(battle: &mut Battle) {
    battle.step(taunt(true)).unwrap();
    assert_eq!(battle.activity(PLAYER), Taunting);
}

fn no_award(b: &Battle, frame: &crate::BattleFrame) -> bool {
    b.unison_gauge() == 0 && !frame.cues.contains(&Cue::UnisonReady)
}

commands! {
    taunt_cancel_activates_guard_and_advances_movement_once(
        b[PLAYER] = controlled(true, mode); mode in [Control::Manual, Control::SemiAuto]
    ) {
        {
            b.actors[PLAYER].equipment.taunt_guard = true;
            enter(b);
            let owner = &mut b.actors[PLAYER];
            owner.movement.direction = [0., 0., 1.];
            owner.movement.forward = 4.;
            let before = owner.position;
        }
        guard() [p] -> frame => [
            no_award(b, &frame), b.activity(PLAYER) => Guarding, p.guard.active,
            p.reaction.protection => Protection::default(),
            p.position => [before[0], before[1], before[2] + 4.], p.movement.forward < 4.,
        ];
        guard() [p] => [p.guard.active];
        Tick => [b.activity(PLAYER) => Idle];
    }

    taunt_cancel_uses_guard_hold_only_and_requires_live_trait(
        b[PLAYER] = controlled(enabled, Control::Manual);
        (enabled, held) in [(false, false), (false, true), (true, false), (true, true)]
    ) {
        {
            enter(b);
            let tp = b.actors[PLAYER].tp;
            let mut buttons = guard();
            let input = &mut buttons.controllers[0];
            input.guard.held = held;
            input.guard.pressed = true;
            input.attack.pressed = true;
            input.assigned_arte = Some(crate::TechniqueId(1));
            input.taunt.pressed = true;
            input.horizontal_pressed = -1;
            input.stick = [-70, 70];
        }
        buttons [p] -> frame => [
            no_award(b, &frame), b.activity(PLAYER) => if enabled && held { Guarding } else { Taunting },
            p.guard.active => (enabled && held), p.tp => tp,
        ];
    }

    taunt_cancel_blocks_contact_immediately_without_preventing_lethal_damage(
        b[PLAYER] = controlled(true, Control::Manual); hp in [50, 1]
    ) {
        {
            b.actors[PLAYER].equipment.taunt_guard = true;
            enter(b);
        }
        guard() [p] => [p.guard.active];
        {
            b.actors[PLAYER].hp = hp;
            b.actors[PLAYER].guard.reduction = 50;
            b.actors[PLAYER].guard.break_pressure = 31;
            b.actors[PLAYER].facing_direction = [1., 0., 0.];
            b.actors[1].facing_direction = [-1., 0., 0.];
            let mut rule = crate::tests::hit();
            rule.power = Power::Fixed(9);
            rule.hitstun = 5;
            let hit = contact(b, rule);
        } => [
            hit.protection => HitProtection::None, hit.amount => 4,
            hp <= hit.amount || matches!(hit.guard, GuardResult::Blocked { .. }),
            hit.hp_change => -hp.min(4), b.unison_gauge() => 0,
            b.activity(PLAYER) => if hp == 1 { Defeated } else { Guarding },
        ];
    }

    escape_cancels_taunt_without_awarding_gauge_or_entering_guard(
        b[PLAYER] = controlled(true, Control::Manual)
    ) {
        {
            enter(b);
            b.recognize_escape(true)?;
        } => [b.recognize_result() => Some(crate::BattleResult::Escaped)];
        guard() [p] -> frame => [no_award(b, &frame), b.activity(PLAYER) => Escaping, !p.guard.active];
    }
}
