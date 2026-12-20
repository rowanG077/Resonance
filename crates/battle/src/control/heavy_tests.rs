//! Heavy uses effective layers; Guard and normal buffering have different gates.
use super::*;
use crate::conditions::{Condition, ConditionSet, Conditions, Layers};

/// Equip the heavy overlay through the same transaction as a live gear switch.
fn guarded(mut battle: Battle, heavy: bool) -> Result<Battle> {
    let mut replacement = battle.actors[PLAYER].clone();
    replacement.conditions = Conditions::new(Layers {
        equipment_overlay: if heavy {
            Condition::Heavy.into()
        } else {
            ConditionSet::EMPTY
        },
        ..replacement.conditions.layers()
    });
    crate::tests::equip(&mut battle, PLAYER, replacement)?;
    battle.step(guard_input())?;
    Ok(battle)
}

commands! {
    heavy_blocks_rising_attack_from_guard_without_committing_selection(
        b[PLAYER] = guarded(battle(mode), heavy)?;
        (mode, heavy) in [(Manual, true), (SemiAuto, true), (Manual, false), (SemiAuto, false)]
    ) {
        player_buttons(true, false, true, [0, 80]) -> first[actor] => [
            actor.activity => if heavy { Activity::Guarding } else { Activity::Approaching },
            first.actions.is_empty(),
        ];
        { if heavy { continue; } } Tick -> attack[actor] => [
            actor.activity => Activity::Action, b.action_definition(attack.actions[0].0) => Some(ActionKey(1)),
        ];
    }

    heavy_leaves_other_normals_and_techniques_available(
        b[PLAYER] = guarded(shortcuts_battle(Manual), true)?
    ) {
        {
            for (stick, expected) in [([0, 0], 0), ([0, -80], 2), ([80, 0], 3)] {
                let mut normal = guarded(battle(Manual), true)?;
                normal.step(player_buttons(true, false, true, stick))?;
                let id = normal.idle()?.actions[0].0;
                assert_eq!(normal.action_definition(id), Some(ActionKey(expected)), "stick {stick:?}");
            }
        } player_buttons(false, true, true, [0; 2]), Tick [actor] => [
            b.has_sequence(ARTE), actor.tp => 36,
        ];
    }
}
