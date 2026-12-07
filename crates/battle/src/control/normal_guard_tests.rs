use super::*;
use crate::ProtectionMode;
use crate::tests::scenario::Step::Interrupt;

scenarios! {
    normal_guard_is_admitted_only_for_the_opening_attack(
        @owned mut prepared = prepared(Manual);
        (enabled, chained) in [(true, false), (false, false), (true, true)]
    ) {
        {
            prepared.actors[0].equipment.normal_guard = enabled;
            let attack = prepared.attack_mut(0);
            attack.end_at = attack.chain_at.unwrap();
            let mut b = prepared.finish()?;

            b.start_control_normal(PLAYER, NormalAttack::Neutral, &mut vec![])?;
            let (id, _) = b.actor_sequence(ActorId(0)).unwrap();
            let id = *id;
            if chained {
                b.idle()?;
                b.press_attack([80, 0], ActionKey(3))?;
                assert_eq!(
                    b.actors[0].reaction.protection.mode,
                    ProtectionMode::None
                );
                continue;
            }
            let protection = b.actors[0].reaction.protection;
            assert_eq!(protection.mode == ProtectionMode::Armor, enabled);
            if !enabled {
                continue;
            }
        } => [protection.remaining > 0];
        { b.play(Pause)?; } => [b.actors[0].reaction.protection => protection];
        { b.idle()?; } => [b.actors[0].reaction.protection.mode => ProtectionMode::Armor];
        {
            let protection = b.actors[0].reaction.protection;
            let mut replacement = b.actors[0].clone();
            replacement.equipment.normal_guard = false;
            crate::tests::equip(&mut b, PLAYER, replacement)?;
        } => [b.actors[0].reaction.protection => protection];
        { b.play(Interrupt(id))?; } =>
            [b.activity(PLAYER) => Activity::Idle, b.action_age(id) => None];
    }
}
