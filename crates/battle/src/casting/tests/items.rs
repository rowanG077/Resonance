use super::*;

fn pending(battle: &mut Battle) -> crate::item::Release {
    let request = crate::item::Release {
        user: CASTER,
        target: CASTER,
        item: 1,
    };
    // These callback tests isolate the already-admitted reservation. The item
    // module separately tests public queue validation and storage consumption.
    battle.items.pending = Some(request);
    request
}

fn reserve_primary(battle: &mut Battle) {
    battle
        .release_test_spell(TARGET, SpellSlot::Primary, &mut vec![])
        .unwrap()
        .expect("fixture resident slot is vacant");
}
pub(super) fn occupy_primary(battle: &mut Battle) {
    reserve_primary(battle);
    battle.idle().unwrap();
}

#[test]
fn pending_item_cancels_chanting_without_payment() {
    for (control, occupied) in [(Manual, false), (SemiAuto, false), (Auto, true)] {
        let mut battle = super::spell_charge::charged(control, 30);
        if occupied {
            occupy_primary(&mut battle);
        }
        battle.play(BEGIN).unwrap();
        let request = pending(&mut battle);
        let tp = battle.actors[0].tp;
        let frame = battle.idle().unwrap();
        assert_eq!(frame.actors[0].activity, Recovering);
        assert_eq!(frame.actors[0].tp, tp);
        assert_eq!(battle.technique_uses(CASTER, BASE_TECHNIQUE), Some(49));
        assert_eq!(battle.pending_item(), Some(request));
        assert_cue!(not frame.cues, Cue::Released { .. } | Cue::ItemNotice { .. });
        assert!(
            !battle
                .sequences()
                .any(|(_, row)| matches!(row.definition.execution, ActionExecution::Casting(_)))
        );
    }
}

#[test]
fn pending_item_does_not_cancel_zero_count_release_or_occupied_release_wait() {
    for occupied in [false, true] {
        let mut battle = battle(Auto, 1, CASTER_TP);
        battle.play(BEGIN).unwrap();
        battle.idle().unwrap();
        assert_eq!(battle.casting_remaining(CASTER), Some(0));
        if occupied {
            // Reserve the slot without advancing the ready cast.
            reserve_primary(&mut battle);
        }
        let request = pending(&mut battle);
        let tp = battle.actors[0].tp;
        let frame = battle.idle().unwrap();
        assert_eq!(frame.release_count(), usize::from(!occupied));
        assert_eq!(frame.actors[0].tp, if occupied { tp } else { tp - 7 });
        assert_eq!(battle.pending_item(), Some(request));
        assert_cue!(not frame.cues, Cue::ItemNotice { .. });
    }
}
