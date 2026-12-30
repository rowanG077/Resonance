use resonance_events::{Actor, ActorMotion, EventRuntime, GameWorld, ResourceLibrary, battle};
use std::sync::Arc;
use symphonia_script::{NativeCall, Program, Width};
#[path = "../../game/tests/common/menu_fixture.rs"]
mod source;

fn resources() -> Arc<ResourceLibrary> {
    static SOURCE: std::sync::OnceLock<Arc<ResourceLibrary>> = std::sync::OnceLock::new();
    SOURCE
        .get_or_init(|| {
            let (_, library) = source::library_with(|root| {
                use serde_json::json;
                source::write(
                    root,
                    "battle/formations/bridge/formation.jsonc",
                    &json!({"actors":[]}),
                )?;
                source::write(
                    root,
                    "bindings/formations.jsonc",
                    &json!({"1":"battle/formations/bridge"}),
                )?;
                source::write(
                    root,
                    "battle/arenas/bridge/arena.jsonc",
                    &json!({"light_position":[0.,0.,0.],"layers":[]}),
                )?;
                source::write(
                    root,
                    "bindings/arenas.jsonc",
                    &json!({"13":"battle/arenas/bridge"}),
                )?;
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

fn native(words: &mut Vec<u16>, call: NativeCall, args: &[i32]) {
    for &arg in args {
        words.extend([
            0x0200,
            arg as u16,
            (arg as u32 >> 16) as u16,
            0x3000,
            0x4000,
        ]);
    }
    words.push(0x2000 | call as u16);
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
    let mut words = vec![4, 0, 0, 0];
    for bit in [40, 41] {
        native(&mut words, NativeCall::StartBattle, args);
        words.push(0x3000);
        native(&mut words, NativeCall::SetEventBit, &[bit]);
    }
    words.push(0x20ff);
    let program = Program::decode(
        &words
            .into_iter()
            .flat_map(u16::to_be_bytes)
            .collect::<Vec<_>>(),
    )?;
    EventRuntime::with_state(Arc::new(program), resources(), world, Default::default())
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
    let mut words = vec![4, 0, 0, 0];
    native(&mut words, NativeCall::SetActorProperty, &[1, 7, 0]);
    native(&mut words, NativeCall::StartBattle, &arguments(0));
    words.push(0x20ff);
    let program = Program::decode(
        &words
            .into_iter()
            .flat_map(u16::to_be_bytes)
            .collect::<Vec<_>>(),
    )
    .unwrap();
    let mut events =
        EventRuntime::with_state(Arc::new(program), resources(), world, Default::default())
            .unwrap();
    for _ in 0..3 {
        events.step().unwrap();
        assert_eq!(events.world.actors[&1].model_heading(), 25.);
    }
    events
        .world
        .battle_request
        .take()
        .unwrap()
        .complete(battle::Outcome::Victory)
        .unwrap();
    events.step().unwrap();
    assert_eq!(events.world.actors[&1].model_heading(), 205.);
}

#[test]
fn battle_holds_the_field_after_request_transfer_and_resumes_each_caller_once() {
    let mut events = start(&arguments(0), world()).unwrap();
    let first = events.world.battle_request.take().unwrap();
    assert_eq!(
        first.setup,
        battle::Setup {
            route: [0; 5],
            encounter: resonance_events::battle::Encounter::Formation(
                resources()
                    .key::<resonance_content::battle_rules::Formation>(
                        &symphonia_script_vm::NativeValue::Scalar(1)
                    )
                    .unwrap()
            ),
            arena: resources()
                .key::<resonance_content::battle_stage::document::Definition>(
                    &symphonia_script_vm::NativeValue::Scalar(13)
                )
                .unwrap(),
            defeat: battle::DefeatPolicy::GameOver,
            music: None,
        }
    );
    for _ in 0..30 {
        assert!(events.battle_pending());
        assert!(!events.player_has_control());
        events.step().unwrap();
        assert_eq!(events.tick(), 12);
        assert_eq!(events.world.actors[&1].position, [0.; 3]);
        assert!(events.world.event_flags.is_empty());
        assert_eq!(events.world.party.as_ref().unwrap().gald, 500);
    }
    first.complete(battle::Outcome::Victory).unwrap();
    assert!(!events.battle_pending());
    assert!(
        !events.player_has_control(),
        "caller has not consumed its result"
    );
    assert!(first.complete(battle::Outcome::Victory).is_err());
    events.step().unwrap();
    assert_eq!(events.tick(), 13);
    assert_eq!(events.world.actors[&1].position, [1., 0., 0.]);
    assert!(events.world.event_flags.is_empty());
    assert!(events.world.battle_request.is_none());
    assert_eq!(events.memory().read(0x24, Width::S32).unwrap(), 2);
    events.step().unwrap();
    assert_eq!(events.tick(), 14);
    assert_eq!(events.world.actors[&1].position, [2., 0., 0.]);
    assert_eq!(events.world.event_flags, [40].into());
    assert_eq!(events.memory().read(0x20, Width::S32).unwrap(), 2);
    assert_eq!(events.memory().read(0x24, Width::S32).unwrap(), 2);
    assert_eq!(events.memory().read(0x28, Width::S32).unwrap(), 0);
    let second = events.world.battle_request.take().unwrap();
    assert_ne!(first.id(), second.id());
    assert!(first.complete(battle::Outcome::Escaped).is_err());
    events.step().unwrap();
    assert_eq!(events.tick(), 14);
    second.complete(battle::Outcome::Escaped).unwrap();
    events.step().unwrap();
    assert_eq!(events.world.event_flags, [40].into());
    assert_eq!(events.memory().read(0x24, Width::S32).unwrap(), 1);
    events.step().unwrap();
    assert!(events.player_has_control());
    assert_eq!(events.world.event_flags, [40, 41].into());
    assert_eq!(events.memory().read(0x24, Width::S32).unwrap(), 1);
}

#[test]
fn fatal_defeat_does_not_resume_and_retiring_field_invalidates_late_results() {
    let mut events = start(&arguments(2), world()).unwrap();
    let request = events.world.battle_request.take().unwrap();
    assert!(request.complete(battle::Outcome::Defeat).is_err());
    assert!(request.is_pending());
    events.step().unwrap();
    assert!(events.world.event_flags.is_empty());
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
    events.step().unwrap();
    assert_eq!(events.memory().read(0x24, Width::S32).unwrap(), 3);
    assert!(events.world.battle_request.is_none());
    events.step().unwrap();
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
    let mut main = Vec::new();
    native(&mut main, NativeCall::SpawnEvent, &[42]);
    main.push(0x3000);
    native(&mut main, NativeCall::YieldCommand, &[0, 1]);
    native(&mut main, NativeCall::StartBattle, &arguments(0));
    main.extend([0x3000, 0x20ff]);
    let mut background = Vec::new();
    native(&mut background, NativeCall::YieldCommand, &[0, 1]);
    native(&mut background, NativeCall::SetEventBit, &[70]);
    background.push(0x20ff);
    let mut foreground = Vec::new();
    native(&mut foreground, NativeCall::SetEventBit, &[71]);
    foreground.push(0x20ff);
    let mut words = vec![
        16,
        0,
        0,
        2,
        0,
        2,
        0,
        42,
        0,
        main.len() as u16,
        0,
        1,
        0,
        43,
        0,
        (main.len() + background.len()) as u16,
    ];
    words.extend(main);
    words.extend(background);
    words.extend(foreground);
    let program = Arc::new(
        Program::decode(
            &words
                .into_iter()
                .flat_map(u16::to_be_bytes)
                .collect::<Vec<_>>(),
        )
        .unwrap(),
    );
    let mut events =
        EventRuntime::with_state(program, resources(), world(), Default::default()).unwrap();
    assert!(events.trigger(43, false).unwrap());
    events.step().unwrap();
    assert_eq!(events.tick(), 13);
    assert_eq!(events.world.event_flags, [71].into());
    let request = events.world.battle_request.take().unwrap();
    assert!(
        !events.trigger(43, false).unwrap(),
        "pending battle owns field input"
    );
    events.step().unwrap();
    assert_eq!(events.tick(), 13);
    request.complete(battle::Outcome::Victory).unwrap();
    events.step().unwrap();
    assert_eq!(events.world.event_flags, [70, 71].into());
}

#[test]
fn battle_result_is_published_before_the_caller_runs_its_reward_once() {
    // Completing the battle wait resumes the caller on the following update.
    // The service visit must publish the result without executing any caller
    // opcode. A non-idempotent reward makes accidental replay observable.
    let mut words = vec![4, 0, 0, 0];
    native(&mut words, NativeCall::StartBattle, &arguments(0));
    words.push(0x3000);
    native(&mut words, NativeCall::AddGald, &[7]);
    words.extend([0x3000, 0x20ff]);
    let program = Arc::new(
        Program::decode(
            &words
                .into_iter()
                .flat_map(u16::to_be_bytes)
                .collect::<Vec<_>>(),
        )
        .unwrap(),
    );
    let resources = resources();
    let mut events =
        EventRuntime::with_state(program, resources, world(), Default::default()).unwrap();
    let request = events.world.battle_request.take().unwrap();
    request.complete(battle::Outcome::Victory).unwrap();

    events.step().unwrap();
    assert_eq!(events.tick(), 13);
    assert_eq!(events.memory().read(0x24, Width::S32).unwrap(), 2);
    assert_eq!(events.world.party.as_ref().unwrap().gald, 500);
    assert!(!events.battle_pending());
    assert!(events.world.battle_request.is_none());
    assert!(request.complete(battle::Outcome::Victory).is_err());

    events.step().unwrap();
    assert_eq!(events.tick(), 14);
    assert_eq!(events.world.party.as_ref().unwrap().gald, 507);
    for _ in 0..3 {
        events.step().unwrap();
        assert_eq!(events.world.party.as_ref().unwrap().gald, 507);
        assert!(events.world.battle_request.is_none());
    }
    assert!(request.complete(battle::Outcome::Victory).is_err());
}

#[test]
fn field_battle_resumes_with_a_typed_result_and_preserves_scenario_scratch() -> anyhow::Result<()> {
    let mut modules = resonance_script_content::modules();
    modules.insert(
        "bridge".into(),
        r#"
        script field;
        use game::battle;
        use game::party;
        use game::story;
        asset Foes: battle::Formation = "battle/formations/bridge";
        asset Arena: battle::Arena = "battle/arenas/bridge";
        pub task run() {
            let leader = party::leader();
            let reserve = party::formation_at(4);
            let fighter = battle::Fighter::Member(reserve, battle::Control::SemiAuto);
            let empty = battle::Fighter::Empty;
            let options = battle::Options {
                coliseum: true,
                music: battle::Theme::Default,
                lineup: battle::Lineup::Selected([fighter, empty, empty, empty]),
            };
            let result = await battle::start_with(Foes, Arena, battle::DefeatPolicy::ResumeEvent, options);
            if result != battle::Outcome::Defeat { return; }
            party::recover(reserve);
            story::set_named_flag("test/tried", party::leader() == leader);
            story::set_flag(41, story::named_flag("test/tried"));
        }
    "#
        .into(),
    );
    let program = symphonia_script_compiler::compile(
        "bridge",
        &modules,
        &resonance_events::authored::native_declarations(),
    )?
    .program;
    let idle = Program::decode(&[0, 4, 0, 0, 0, 0, 0, 0, 0x20, 0xff])?;
    let mut runtime =
        EventRuntime::with_state(Arc::new(idle), resources(), world(), Default::default())?;
    let party = runtime.world.party.as_mut().unwrap();
    party.formation = (1..=5).map(source::character).collect();
    party.field_leader = Some(source::character(2));
    party.settings.battle_controls[0] = 2;
    let initial = party.clone();
    let reserve = source::character(5);
    let unchanged = |world: &GameWorld| {
        let party = world.party.as_ref().unwrap();
        assert_eq!(party.formation, initial.formation);
        assert_eq!(party.field_leader, initial.field_leader);
        assert_eq!(party.battle_rules, initial.battle_rules);
        assert_eq!(
            party.settings.battle_controls,
            initial.settings.battle_controls
        );
    };
    let program = Arc::new(program);
    runtime.start_authored(program.clone(), "bridge::run", &[])?;
    runtime.step()?;
    unchanged(&runtime.world);
    let request = runtime.world.battle_request.take().unwrap();
    let field = runtime.world.party.as_ref().unwrap();
    assert_eq!(
        request.selected_members().unwrap(),
        std::slice::from_ref(&reserve)
    );
    let mut candidate = request.battle_party(field);
    assert_eq!(candidate.formation, [reserve.clone()]);
    assert_eq!(candidate.field_leader.as_ref(), Some(&reserve));
    assert!(candidate.battle_rules.coliseum);
    assert_eq!(candidate.settings.battle_controls[0], 1);
    let index = candidate.member_index(&reserve).unwrap();
    candidate.members[index].hp = 0;
    candidate.gald += 10;
    request.restore_field_settings(&mut candidate, field);
    runtime.world.party = Some(candidate);
    request.complete(battle::Outcome::Defeat).unwrap();
    runtime.step()?;
    runtime.step()?;
    unchanged(&runtime.world);
    let party = runtime.world.party.as_ref().unwrap();
    assert_eq!(party.gald, initial.gald + 10);
    assert_eq!(
        party.members[index].hp,
        party.members[index].maximum_vitals()[0]
    );
    assert!(runtime.world.event_flags.contains(&41));
    assert_eq!(runtime.memory().read(0x24, Width::S32).unwrap(), 0);

    let task = runtime.start_authored(program.clone(), "bridge::run", &[])?;
    runtime.step()?;
    assert!(runtime.battle_pending());
    runtime.cancel_authored(task)?;
    assert!(runtime.world.battle_request.is_none());
    unchanged(&runtime.world);

    runtime.start_authored(program, "bridge::run", &[])?;
    runtime.step()?;
    assert!(runtime.skip_battle_as_victory().unwrap());
    unchanged(&runtime.world);
    let stats = &runtime.world.party.as_ref().unwrap().battles;
    assert_eq!(stats.count(Some(&reserve)), 1);
    assert_eq!(stats.count(Some(&source::character(1))), 0);
    Ok(())
}
