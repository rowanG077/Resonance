//! Battle-flag instruction dispatch and persistence, without assets or devices.
use super::tests::{data, roster};
use crate::scene::{Timeline, fixture, scene};
use crate::{EventRuntime, GameWorld, SavedProgress};
use symphonia_script::Width;

fn runtime(world: GameWorld, calls: &[(i32, i32)], wait: bool) -> EventRuntime {
    scene! {
        from world;
        using fixture::resources(data());
        main: when(wait; YieldCommand(0, 1)),
            repeat((index, &(selector, value)) in calls.iter().enumerate();
                ConfigureBattleRules(selector, value), save_result(0x100 + index as u16 * 4));
        registry: &[];
    }
}

fn world(flags: u16) -> GameWorld {
    let mut party = roster(&data());
    party.battle_rules.modifiers = flags;
    GameWorld {
        story: crate::Story {
            random_state: 0x12345678,
            ..crate::Story::new(party)
        },
        ..Default::default()
    }
}

#[test]
fn battle_flags_exchange_supported_values_and_return_previous_value() {
    let world = world(8);
    let random = world.random_state;
    let gameplay = world.gameplay_random;
    let events = runtime(world, &[(0, 0), (0, 8), (0, 0)], false);
    for (index, old) in [8, 0, 8].into_iter().enumerate() {
        assert_eq!(events.scalar(0x100 + index as u16 * 4), old);
    }
    assert_eq!(events.party().battle_rules.modifiers, 0);
    assert_eq!(events.world.random_state, random);
    assert_eq!(events.world.gameplay_random, gameplay);
}

#[test]
fn battle_flags_reject_unsupported_inputs_atomically() {
    for (selector, value) in [
        (0, -1),
        (0, 65536),
        (0, 65544),
        (0, -65528),
        (-1, 0),
        (6, 8),
        (i32::MIN, 8),
        (i32::MAX, 8),
    ] {
        let world = world(8);
        let before = world.party.as_ref().unwrap().battle_rules;
        let random = world.random_state;
        let gameplay = world.gameplay_random;
        let mut events = runtime(world, &[(selector, value)], true);
        let error = format!("{:#}", events.step().unwrap_err());
        assert!(
            error.contains(if selector == 0 {
                "unsupported saved battle flags"
            } else {
                "unknown battle rule"
            }),
            "{error}"
        );
        assert_eq!(events.party().battle_rules, before);
        assert_eq!(events.world.random_state, random);
        assert_eq!(events.world.gameplay_random, gameplay);
    }
}

#[test]
fn battle_flags_survive_field_transfer_and_saved_progress() {
    let data = data();
    let mut world = world(0);
    world.party.as_mut().unwrap().unison_gauge = 37;
    world.event_flags.insert(77);
    let events = runtime(world, &[(0, 8)], false);
    let (transferred, memory) = events.persistent_state().unwrap().into_world();
    assert_eq!(
        transferred.party.as_ref().unwrap().battle_rules.modifiers,
        8
    );
    assert_eq!(memory.read(0x100, Width::S32).unwrap(), 0);
    assert!(transferred.event_flags.contains(&77));
    let saved = events.save_progress().unwrap();
    let value = serde_json::to_value(&saved).unwrap();
    let restored: SavedProgress = serde_json::from_value(value.clone()).unwrap();
    let (restored, _) = restored.into_state(&data).unwrap().into_world();
    let party = restored.party.as_ref().unwrap();
    assert_eq!((party.battle_rules.modifiers, party.unison_gauge), (8, 37));
    assert_eq!(restored.random_state, events.world.random_state);
    assert_eq!(restored.gameplay_random, events.world.gameplay_random);
    assert_eq!(restored.event_flags, events.world.event_flags);

    for flags in [1u16, 9, 0x0150, 0x03ff, 0x0400, 0x8000, 65535] {
        let mut edited = value.clone();
        edited["party"]["battle_rules"]["modifiers"] = flags.into();
        let progress: SavedProgress = serde_json::from_value(edited).unwrap();
        let (world, _) = progress.into_state(&data).unwrap().into_world();
        let party = world.story.party.unwrap();
        let supported = flags & crate::battle::Rules::SUPPORTED_MODIFIERS;
        assert_eq!(party.battle_rules.modifiers, supported, "{flags:#06x}");
        assert_eq!(
            party.initial_unison_full().unwrap(),
            flags & 8 != 0,
            "{flags:#06x}"
        );
    }
    for outside_u16 in [-1, 65536] {
        let mut invalid = value.clone();
        invalid["party"]["battle_rules"]["modifiers"] = outside_u16.into();
        assert!(serde_json::from_value::<SavedProgress>(invalid).is_err());
    }
}
