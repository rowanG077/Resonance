use crate::scene::{Timeline, checkpoints, commands, fixture, formation, scene, scenes};
use battle::Outcome::{Defeat, Escaped, Victory};
use resonance_events::{Actor, ActorMotion, EventRuntime, GameWorld, ResourceLibrary, battle};
use std::sync::Arc;

fn resources() -> Arc<ResourceLibrary> {
    static SOURCE: std::sync::OnceLock<Arc<ResourceLibrary>> = std::sync::OnceLock::new();
    SOURCE
        .get_or_init(|| {
            let (_, library) = fixture::package(serde_json::json!({
                "battle/formations/bridge/formation.jsonc": {"actors":[]},
                "bindings/formations.jsonc": {"1":"battle/formations/bridge"},
                "battle/arenas/bridge/arena.jsonc": {"light_position":[0.,0.,0.],"layers":[]},
                "bindings/arenas.jsonc": {"13":"battle/arenas/bridge"}
            }))
            .unwrap();
            Arc::new(fixture::resources(fixture::session(&library).unwrap()))
        })
        .clone()
}

fn world() -> GameWorld {
    let mut world = GameWorld::default();
    // The bridge retains this admitted party; combat preparation owns activation.
    let mut party = fixture::party(&resources());
    party.gald = 500;
    world.party = Some(party);
    world.input_enabled = true;
    world.tick = 12;
    let mut actor = Actor::new(1, [0.; 3]);
    actor.motion = Some(ActorMotion {
        target: [10., 0., 0.],
        speed: 1.,
    });
    world.actors.insert(1, actor);
    world
}

fn battles(args: &[i32], world: GameWorld) -> anyhow::Result<EventRuntime> {
    let main =
        commands![repeat(bit in [40, 41]; StartBattle(..args), evaluate(), SetEventBit(bit))];
    let program = crate::scene::program(&main, &[], None);
    EventRuntime::with_state(program, resources(), world, Default::default())
}

fn arguments(defeat_allowed: i32) -> [i32; 12] {
    // The last three arguments are reserved.
    [1, 13, defeat_allowed, 0, 0, 0, 0, 0, 0, -5, 1234, 99]
}

scenes! {
    battle_entry_holds_the_last_presented_facing_when_a_script_unlocks_it(e) {
        setup {
            let mut world = world();
            let actor = world.actors.get_mut(&1).unwrap();
            actor.motion = None;
            actor.face(205.);
            actor.heading_lock = 1;
            actor.appearance.fixed_heading = Some(25.);
        }
        from world;
        using resources();
        main: SetActorProperty(1, 7, 0), StartBattle(..arguments(0));
        registry: &[];
        =>
        each(3): e.actor(1).model_heading() => 25.;
        run: e.world.battle_request.take().unwrap().complete(Victory).unwrap();
        after(1): e.actor(1).model_heading() => 205.;
    }

    battle_holds_the_field_after_request_transfer_and_resumes_each_caller_once(e) {
        start battles(&arguments(0), world()).unwrap();
        let first = e.world.battle_request.take().unwrap();
        let library = resources();
        let expected = formation::native_formation(
            library.library.as_ref().unwrap(), 1, 13, battle::DefeatPolicy::GameOver,
        ).unwrap();
        now: first.setup => expected;
        run: for _ in 0..30 {
            checkpoints! { e;
                now: e.battle_pending(), !e.player_has_control();
                after(1): e.tick() => 12, e.actor(1).position => [0.; 3], e.flags().is_empty(),
                    e.party().gald => 500;
            }
        };
        run: first.complete(Victory).unwrap();
        // The caller has not consumed its result yet.
        now: !e.battle_pending(), !e.player_has_control(), first.complete(Victory).is_err();
        after(1): e.tick() => 13, e.actor(1).position => [1., 0., 0.], e.flags().is_empty(),
            e.world.battle_request.is_none(), e.scalar(0x24) => 2;
        after(1): e.tick() => 14, e.actor(1).position => [2., 0., 0.], e.flags() => [40],
            e.result() => 2, e.scalar(0x24) => 2, e.scalar(0x28) => 0;
        let second = e.world.battle_request.take().unwrap();
        now: first.id() != second.id(), first.complete(Escaped).is_err();
        after(1): e.tick() => 14;
        run: second.complete(Escaped).unwrap();
        after(1): e.flags() => [40], e.scalar(0x24) => 1;
        after(1): e.player_has_control(), e.flags() => [40, 41], e.scalar(0x24) => 1;
    }

    fatal_defeat_does_not_resume_and_retiring_field_invalidates_late_results(e) {
        start battles(&arguments(2), world()).unwrap();
        let request = e.world.battle_request.take().unwrap();
        now: request.complete(Defeat).is_err(), request.is_pending();
        after(1): e.flags().is_empty();
        run: e.cancel();
        now: !request.is_pending(), request.complete(Victory).is_err(),
            !e.battle_pending(), e.world.battle_request.is_none();
    }

    request_pass_keeps_foreground_dispatch_but_holds_later_background_events(e) {
        from world();
        using resources();
        main: SpawnEvent(42), evaluate(), YieldCommand(0, 1),
            StartBattle(..arguments(0)), evaluate();
        registry: &[
            (2, 42, &commands![YieldCommand(0, 1), SetEventBit(70)]),
            (1, 43, &commands![SetEventBit(71)]),
        ];
        =>
        now: e.trigger(43, false).unwrap();
        after(1): e.tick() => 13, e.flags() => [71];
        let request = e.world.battle_request.take().unwrap();
        now: !e.trigger(43, false).unwrap(); // The pending battle owns field input.
        after(1): e.tick() => 13;
        run: request.complete(Victory).unwrap();
        after(1): e.flags() => [70, 71];
    }

    battle_result_is_published_before_the_caller_runs_its_reward_once(e) {
        // A non-idempotent reward distinguishes publishing a result from resuming the caller.
        from world();
        using resources();
        main: StartBattle(..arguments(0)), evaluate(), AddGald(7), evaluate();
        registry: &[];
        =>
        let request = e.world.battle_request.take().unwrap();
        run: request.complete(Victory).unwrap();
        after(1): e.tick() => 13, e.scalar(0x24) => 2, e.party().gald => 500,
            !e.battle_pending(), e.world.battle_request.is_none(),
            request.complete(Victory).is_err();
        after(1): e.tick() => 14, e.party().gald => 507;
        each(3): e.party().gald => 507, e.world.battle_request.is_none();
        now: request.complete(Victory).is_err();
    }
}

#[test]
fn allowed_defeat_and_dropped_field_have_distinct_completion_paths() {
    let mut events = battles(&arguments(7), world()).unwrap();
    let request = events.world.battle_request.take().unwrap();
    assert_eq!(request.setup.defeat, battle::DefeatPolicy::ResumeEvent);
    request.complete(Defeat).unwrap();
    assert_eq!(events.after(1).scalar(0x24), 3);
    assert!(events.world.battle_request.is_none());
    events.after(1);
    let next = events.world.battle_request.take().unwrap();
    drop(events);
    assert!(!next.is_pending());
    assert!(next.complete(Victory).is_err());
}

#[test]
fn invalid_setup_fails_before_publishing_a_request() {
    let mut no_party = world();
    no_party.party = None;
    assert!(battles(&arguments(0), no_party).is_err());
    for (index, value) in [(0, -1), (1, -1), (3, -2)] {
        let mut args = arguments(0);
        args[index] = value;
        assert!(battles(&args, world()).is_err(), "argument {index}");
    }
}
