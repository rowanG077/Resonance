use super::*;

#[test]
fn all_divide_release_reuse_and_fresh_battle_lifetime() {
    for effect in [Effect::AllDivide, Effect::AllMultiply] {
        let mut candidate = prepared(party_and_foe());
        set_effect(&mut candidate, 38, effect);
        let mut battle = candidate.finish().unwrap();
        let mut storage = Storage::new(38, 2);
        let flags = |b: &Battle| (b.all_divide_active(), b.all_multiply_active());
        let expected = (effect == Effect::AllDivide, effect == Effect::AllMultiply);
        assert_eq!(flags(&battle), (false, false));
        for count in 1..=2 {
            let frame = storage.release(&mut battle, request(38, 0));
            assert_eq!(flags(&battle), expected);
            assert_eq!(battle.ledger.achievements[0].items, count);
            assert_eq!(battle.ledger.grade(), -5 * count as i16);
            assert_eq!(storage.inventory.get(&38).copied().unwrap_or(0), 2 - count);
            assert_eq!(battle.item_cooldown(), 120);
            assert_cue!(
                frame.cues,
                Cue::ItemNotice {
                    item: 38,
                    duration: 90,
                    ..
                }
            );
            assert!(
                battle
                    .actors
                    .iter()
                    .all(|actor| actor.conditions.effective().is_empty())
            );
            storage.advance(&mut battle, 300);
            assert_eq!(flags(&battle), expected);
        }
        // The flag belongs to one encounter, independently of retained inventory.
        assert!(!super::battle().all_divide_active());
    }
}

#[test]
fn all_divide_invalidated_target_does_not_activate_or_spend() {
    for availability in [ActorAvailability::Dead, ActorAvailability::Petrified] {
        let mut battle = battle();
        battle.set_diagnostics(Diagnostics::new(false));
        let mut storage = stage(&mut battle, request(38, 1), 1);
        battle.actors[1].availability = availability;
        storage.tick(&mut battle);
        assert!(!battle.all_divide_active(), "{availability:?}");
        storage.assert_cancelled(&battle, 38, 1);
        assert_eq!(battle.ledger.grade(), 0);
    }
}

#[test]
fn all_divide_leaves_item_recovery_unchanged() {
    let mut battle = battle();
    let (_, mut storage) = consume(&mut battle, request(38, 0), 1);
    storage.advance(&mut battle, 120);
    battle.actors[1].hp = 1;
    storage.inventory.insert(1, 1);
    storage.release(&mut battle, request(1, 1));
    assert_eq!(battle.actors[1].hp, 99); // 328 * 30 / 100 = 98, unaffected.
    assert!(battle.all_divide_active());
}
