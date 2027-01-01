use crate::scene::{self, bytecode};
use resonance_content::observe;
use resonance_events::{EventRuntime, GameWorld, ResourceLibrary};
use symphonia_script::NativeCall;

#[test]
fn owner_observation_borrows_call_and_service_state_without_polling_or_resuming() {
    // A scenario Call enters a real YieldCommand(2, 0); no VM seek or stack seed.
    let mut main = vec![0x2002, 3, 0x20ff];
    bytecode::native(&mut main, NativeCall::YieldCommand, &[2, 0]);
    main.push(0x2003);
    let program = scene::program(&main, &[], None);
    let mut world = GameWorld::default();
    let dialogue = world
        .show_notice(
            resonance_events::dialogue::ResolvedMessage { tokens: vec![] },
            0,
        )
        .unwrap();
    let mut events = scene::runtime(program, ResourceLibrary::default(), world);
    let read = |events: &EventRuntime| serde_json::to_value(events.observed_instances()).unwrap();
    let initial = read(&events);
    observe!(
        initial[0]["pc"] => 14,
        initial[0]["scenario_return_stack"] => serde_json::json!([2]),
        initial[0]["wait"]["kind"] => "service",
        initial[0]["wait"]["condition"]["kind"] => "complete",
        initial[0]["wait"]["condition"]["operation"]["dialogue_slots"] => serde_json::json!([0]),
        initial[0]["wait"]["ready_at"] => serde_json::Value::Null,
    );
    let before_tick = events.tick();
    for _ in 0..3 {
        assert_eq!(read(&events), initial);
    }
    assert_eq!(events.tick(), before_tick);
    // Reading a now-satisfied operation must not poll the service or set its latch.
    dialogue.complete(None).unwrap();
    let completed = read(&events);
    observe!(
        completed[0]["wait"]["ready_at"] => serde_json::Value::Null,
        completed[0]["wait"]["condition"]["operation"]["outcome"]["kind"] => "completed",
    );
    events.step().unwrap();
    let latched = read(&events);
    assert!(latched[0]["wait"]["ready_at"].is_u64());
    assert_eq!(latched[0]["scenario_return_stack"], serde_json::json!([2]));
    assert_eq!(read(&events), latched);
    events.step().unwrap();
    observe!(events.active_instances() => 0, read(&events) => serde_json::json!([]));
}
