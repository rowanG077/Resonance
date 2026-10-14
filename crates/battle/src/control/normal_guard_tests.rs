use super::*;
use crate::ProtectionMode;

#[test]
fn normal_guard_is_admitted_only_for_the_opening_attack() -> Result<()> {
    for (enabled, chained) in [(true, false), (false, false), (true, true)] {
        let mut prepared = prepared(Manual);
        prepared.actors[0].equipment.normal_guard = enabled;
        let attack = prepared.attack_mut(0);
        attack.end_at = attack.chain_at.unwrap();
        let mut battle = prepared.finish()?;
        let control = battle.prepared.actor_setup[0].control.clone().unwrap();
        battle.start_control_normal(PLAYER, &control, NormalAttack::Neutral, &mut vec![])?;
        let (id, _) = battle.runtime[0].task().action().unwrap();
        let id = *id;
        if chained {
            battle.idle()?;
            battle.press_attack([80, 0], ActionKey(3))?;
            assert_eq!(
                battle.actors[0].reaction.protection.mode,
                ProtectionMode::None
            );
            continue;
        }
        let protection = battle.actors[0].reaction.protection;
        assert_eq!(protection.mode == ProtectionMode::Armor, enabled);
        if !enabled {
            continue;
        }
        assert!(protection.remaining > 0);
        battle.step_paused()?;
        assert_eq!(battle.actors[0].reaction.protection, protection);
        battle.idle()?;
        assert_eq!(
            battle.actors[0].reaction.protection.mode,
            ProtectionMode::Armor
        );
        let protection = battle.actors[0].reaction.protection;
        let mut replacement = battle.actors[0].clone();
        replacement.equipment.normal_guard = false;
        crate::tests::equip(&mut battle, PLAYER, replacement)?;
        assert_eq!(battle.actors[0].reaction.protection, protection);
        battle.step_interrupt(id)?;
        assert_eq!(battle.activity(PLAYER), Activity::Idle);
        assert_eq!(battle.action_age(id), None);
    }
    Ok(())
}
