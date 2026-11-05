#[path = "common/scene.rs"]
pub mod scene;
use resonance_events::{Actor, ActorMotion, EventRuntime, GameWorld, ResourceLibrary, battle};
use scene::{Scene, bytecode, bytecode::native, checkpoints, commands, formation};
use std::sync::Arc;
use symphonia_script::NativeCall;
#[path = "../../game/tests/common/menu_fixture.rs"]
mod source;

fn resources() -> Arc<ResourceLibrary> {
    static SOURCE: std::sync::OnceLock<Arc<ResourceLibrary>> = std::sync::OnceLock::new();
    SOURCE
        .get_or_init(|| {
            let (_, library) = source::library_with(|root| {
                use serde_json::json;
                let formation = "battle/formations/bridge";
                let arena = "battle/arenas/bridge";
                for (file, data) in [
                    (
                        "battle/formations/bridge/formation.jsonc",
                        json!({"actors":[]}),
                    ),
                    ("bindings/formations.jsonc", json!({"1":formation})),
                    (
                        "battle/arenas/bridge/arena.jsonc",
                        json!({"light_position":[0.,0.,0.],"layers":[]}),
                    ),
                    ("bindings/arenas.jsonc", json!({"13":arena})),
                ] {
                    source::write(root, file, &data)?;
                }
                Ok(())
            })
            .unwrap();
            let session =
                resonance_content::session::SessionData::load(&source::files(&library).unwrap())
                    .unwrap();
            Arc::new(ResourceLibrary {
                library: Some(library),
                session_data: Some(Arc::new(session)),
                ..Default::default()
            })
        })
        .clone()
}

fn world() -> GameWorld {
    let mut world = GameWorld::default();
    // The bridge retains this admitted party; combat preparation owns activation.
    let mut party = resonance_events::party::Party::new(
        resources().session_data.as_ref().unwrap(),
        Default::default(),
    )
    .unwrap();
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

fn start(args: &[i32], world: GameWorld) -> anyhow::Result<EventRuntime> {
    let mut main = Vec::new();
    for bit in [40, 41] {
        native(&mut main, NativeCall::StartBattle, args);
        main.push(0x3000);
        native(&mut main, NativeCall::SetEventBit, &[bit]);
    }
    main.push(0x20ff);
    runtime(&main, &[], world)
}

fn runtime(
    main: &[u16],
    records: &[(u16, u32, &[u16])],
    world: GameWorld,
) -> anyhow::Result<EventRuntime> {
    let program = bytecode::decode(bytecode::scenario(main, records))?;
    EventRuntime::with_state(program, resources(), world, Default::default())
}

fn arguments(defeat_allowed: i32) -> [i32; 12] {
    // The last three arguments are reserved.
    [1, 13, defeat_allowed, 0, 0, 0, 0, 0, 0, -5, 1234, 99]
}

#[test]
fn battle_entry_holds_the_last_presented_facing_when_a_script_unlocks_it() {
    let mut world = world();
    let actor = world.actors.get_mut(&1).unwrap();
    actor.motion = None;
    actor.face(205.);
    actor.heading_lock = 1;
    actor.appearance.fixed_heading = Some(25.);
    let main = commands![SetActorProperty(1, 7, 0), StartBattle(..arguments(0))];
    let mut events = runtime(&main, &[], world).unwrap();
    for _ in 0..3 {
        assert_eq!(events.after(1).actor(1).model_heading(), 25.);
    }
    events
        .world
        .battle_request
        .take()
        .unwrap()
        .complete(battle::Outcome::Victory)
        .unwrap();
    assert_eq!(events.after(1).actor(1).model_heading(), 205.);
}

#[test]
fn battle_holds_the_field_after_request_transfer_and_resumes_each_caller_once() {
    let mut events = start(&arguments(0), world()).unwrap();
    let first = events.world.battle_request.take().unwrap();
    assert_eq!(
        first.setup,
        formation::native_formation(
            resources().library.as_ref().unwrap(),
            1,
            13,
            battle::DefeatPolicy::GameOver
        )
        .unwrap()
    );
    for _ in 0..30 {
        checkpoints! { events;
            now: events.battle_pending(), !events.player_has_control();
            after(1): events.tick() => 12, events.actor(1).position => [0.; 3],
                events.world.event_flags.is_empty(), events.party().gald => 500;
        }
    }
    first.complete(battle::Outcome::Victory).unwrap();
    assert!(!events.battle_pending());
    assert!(
        !events.player_has_control(),
        "caller has not consumed its result"
    );
    checkpoints! { events;
        now: first.complete(battle::Outcome::Victory).is_err();
        after(1): events.tick() => 13, events.actor(1).position => [1., 0., 0.],
            events.world.event_flags.is_empty(), events.world.battle_request.is_none(),
            events.scalar(0x24) => 2;
        after(1): events.tick() => 14, events.actor(1).position => [2., 0., 0.],
            events.world.event_flags => [40].into(), events.scalar(0x20) => 2,
            events.scalar(0x24) => 2, events.scalar(0x28) => 0;
    }
    let second = events.world.battle_request.take().unwrap();
    assert_ne!(first.id(), second.id());
    assert!(first.complete(battle::Outcome::Escaped).is_err());
    assert_eq!(events.after(1).tick(), 14);
    second.complete(battle::Outcome::Escaped).unwrap();
    checkpoints! { events;
        after(1): events.world.event_flags => [40].into(), events.scalar(0x24) => 1;
        after(1): events.player_has_control(), events.world.event_flags => [40, 41].into(),
            events.scalar(0x24) => 1;
    }
}

#[test]
fn fatal_defeat_does_not_resume_and_retiring_field_invalidates_late_results() {
    let mut events = start(&arguments(2), world()).unwrap();
    let request = events.world.battle_request.take().unwrap();
    checkpoints! { events;
        now: request.complete(battle::Outcome::Defeat).is_err(), request.is_pending();
        after(1): events.world.event_flags.is_empty();
    }
    events.cancel();
    assert!(!request.is_pending());
    assert!(request.complete(battle::Outcome::Victory).is_err());
    assert!(!events.battle_pending());
    assert!(events.world.battle_request.is_none());
}

#[test]
fn allowed_defeat_and_dropped_field_have_distinct_completion_paths() {
    let mut events = start(&arguments(7), world()).unwrap();
    let request = events.world.battle_request.take().unwrap();
    assert_eq!(request.setup.defeat, battle::DefeatPolicy::ResumeEvent);
    request.complete(battle::Outcome::Defeat).unwrap();
    assert_eq!(events.after(1).scalar(0x24), 3);
    assert!(events.world.battle_request.is_none());
    events.after(1);
    let next = events.world.battle_request.take().unwrap();
    drop(events);
    assert!(!next.is_pending());
    assert!(next.complete(battle::Outcome::Victory).is_err());
}

#[test]
fn invalid_setup_fails_before_publishing_a_request() {
    let mut no_party = world();
    no_party.party = None;
    assert!(start(&arguments(0), no_party).is_err());
    for (index, value) in [(0, -1), (1, -1), (3, -2)] {
        let mut args = arguments(0);
        args[index] = value;
        assert!(start(&args, world()).is_err(), "argument {index}");
    }
}

#[test]
fn request_pass_keeps_foreground_dispatch_but_holds_later_background_events() {
    let main = commands![
        SpawnEvent(42),
        evaluate(),
        YieldCommand(0, 1),
        StartBattle(..arguments(0)),
        evaluate(),
    ];
    let background = commands![YieldCommand(0, 1), SetEventBit(70)];
    let foreground = commands![SetEventBit(71)];
    let mut events = runtime(
        &main,
        &[(2, 42, &background), (1, 43, &foreground)],
        world(),
    )
    .unwrap();
    checkpoints! { events;
        now: events.trigger(43, false).unwrap();
        after(1): events.tick() => 13, events.world.event_flags => [71].into();
    }
    let request = events.world.battle_request.take().unwrap();
    assert!(
        !events.trigger(43, false).unwrap(),
        "pending battle owns field input"
    );
    assert_eq!(events.after(1).tick(), 13);
    request.complete(battle::Outcome::Victory).unwrap();
    assert_eq!(events.after(1).world.event_flags, [70, 71].into());
}

#[test]
fn battle_result_is_published_before_the_caller_runs_its_reward_once() {
    // Completing the battle wait resumes the caller on the following update.
    // The service visit must publish the result without executing any caller
    // opcode. A non-idempotent reward makes accidental replay observable.
    let main = commands![
        StartBattle(..arguments(0)),
        evaluate(),
        AddGald(7),
        evaluate()
    ];
    let mut events = runtime(&main, &[], world()).unwrap();
    let request = events.world.battle_request.take().unwrap();
    request.complete(battle::Outcome::Victory).unwrap();

    checkpoints! { events;
        after(1): events.tick() => 13, events.scalar(0x24) => 2, events.party().gald => 500,
            !events.battle_pending(), events.world.battle_request.is_none(),
            request.complete(battle::Outcome::Victory).is_err();
        after(1): events.tick() => 14, events.party().gald => 507;
    }
    for _ in 0..3 {
        assert_eq!(events.after(1).party().gald, 507);
        assert!(events.world.battle_request.is_none());
    }
    assert!(request.complete(battle::Outcome::Victory).is_err());
}
