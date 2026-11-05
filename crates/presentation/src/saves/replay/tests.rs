use super::{
    events::{current_menu, dialogue_can_advance},
    input::send_input,
    observation::menu_observation,
    *,
};
use crate::{
    menu_fixture as replay_party_source,
    new_game::tests::scenarios::{observe, scenarios},
};
use resonance_content::diagnostics::Diagnostics;
use resonance_game::clock::UPDATE_STEP;
use std::{sync::Arc, time::Duration};

fn wait_app(ready: bool) -> App {
    let mut app = App::new();
    app.insert_resource(crate::diagnostics::Diagnostics(Diagnostics::new(true)))
        .insert_resource(crate::timing::Ready(ready))
        .insert_resource(Persistence {
            store: Store::new(std::env::temp_dir()),
        });
    app
}

scenarios! {
    preparation_waits_without_updates_then_delivers_worker_result(app = wait_app(false)) {
        {
            let updates = Arc::new(AtomicU32::new(0));
            let observed = updates.clone();
            let pending = loading::Pending::spawn("test replay preparation", move |_| {
                thread::sleep(Duration::from_millis(20));
                assert_eq!(observed.load(Ordering::Relaxed), 0);
                Err(anyhow::anyhow!("prepared error"))
            })?;
            app.insert_resource(crate::TitleActive)
                .insert_resource(Clock::default())
                .insert_resource(pending)
                .add_systems(Update, move |world: &mut World| {
                    updates.fetch_add(1, Ordering::Relaxed);
                    let task = world.remove_resource::<loading::Pending>().unwrap();
                    let result = task.poll().unwrap().expect("worker result ready before update");
                    let error = result.err().unwrap();
                    observe!(
                        error.root_cause().to_string() => "prepared error",
                        error.to_string().contains("test replay preparation"),
                    );
                    world.resource_mut::<crate::timing::Ready>().0 = true;
                });
            let mut timed_out = false;
            wait_ready(app, &mut timed_out)?;
        } => [
            !timed_out, !app.world().contains_resource::<loading::Pending>(),
            app.world().resource::<Clock>().0.tick() => 0,
        ];
    }

    ready_scene_does_not_run_an_extra_update(app = wait_app(true)) {
        {
            let mut boot = crate::boot::Playback::default();
            boot.logos = Some(crate::test_support::boot_logos());
            app.insert_resource(boot)
                .add_systems(Update, || panic!("ready scene received an extra update"));
            let mut timed_out = true;
            wait_ready(app, &mut timed_out)?;
        } => [
            !timed_out, app.world().resource::<crate::boot::Playback>().logos.as_ref().unwrap().tick => 0,
        ];
    }
}

fn publish(output: &Path, diagnostics: &Diagnostics, reads: u64, complete: bool) -> Result<()> {
    let mut wave = hound::WavWriter::create(
        output.join("audio.partial.wav"),
        crate::field_audio::PCM_SPEC,
    )?;
    wave.write_sample(123i16)?;
    wave.write_sample(-123i16)?;
    finish_recording(
        output,
        diagnostics,
        wave,
        reads,
        serde_json::json!({"complete": complete}),
    )
}

#[test]
fn recording_publishes_artifacts_then_rejects_incomplete_or_degraded_runs() -> Result<()> {
    for (complete, degraded) in [(true, true), (false, false), (true, false)] {
        let directory = tempfile::tempdir()?;
        let output = directory.path();
        let diagnostics = Diagnostics::new(false);
        if degraded {
            diagnostics.report("battle effect", anyhow::anyhow!("missing texture"))?;
        }
        let count = if degraded { 2 } else { 0 };
        let result = publish(output, &diagnostics, count, complete);
        let valid = complete && !degraded;
        assert_eq!(result.is_ok(), valid);
        if let Err(error) = result {
            assert!(error.to_string().contains("recording.json"));
        }
        let metadata: serde_json::Value =
            serde_json::from_slice(&fs::read(output.join("recording.json"))?)?;
        let samples = hound::WavReader::open(output.join("audio.wav"))?
            .into_samples::<i16>()
            .collect::<std::result::Result<Vec<_>, _>>()?;
        observe!(
            metadata["complete"] => complete, metadata["mode"] => "tolerant", metadata["valid"] => valid,
            metadata["diagnostics"].as_array().unwrap().len() => count as usize,
            !output.join("audio.partial.wav").exists(), samples => [123, -123],
        );
    }
    Ok(())
}

scenarios! {
    paranoid_recording_preserves_late_read_failure_and_no_success_manifest(dir = tempfile::tempdir()?) {
        {
            let output = dir.path();
            let error = publish(output, &Diagnostics::new(true), 1, true).unwrap_err();
        } => [
            error.to_string() => "checkpoint replay read an unprepared asset",
            !output.join("recording.json").exists(), output.join("audio.wav").is_file(),
        ];
    }

    tolerant_recording_keeps_output_write_failures_actionable(dir = tempfile::tempdir()?) {
        {
            fs::create_dir(dir.path().join("recording.json"))?;
            let diagnostics = Diagnostics::new(false);
            let result = publish(dir.path(), &diagnostics, 0, true);
        } => [result.is_err(), !diagnostics.has_errors()];
    }
}

fn checkpoint_fixture(party: resonance_events::party::Party) -> FieldCheckpoint {
    use resonance_events::{SavedProgress, camera::CameraSettings};
    FieldCheckpoint {
        field: resonance_content::field::document::Key::new("fields/test/checkpoint").unwrap(),
        new_game_plus: false,
        position: [0.; 3],
        heading: 0.,
        played_ticks: 100,
        allow_incomplete_scripts: false,
        camera: Some(CameraSettings {
            axes: [true; 3],
            fixed_position: [0.; 3],
            angles: [0.; 3],
            offset: [0.; 3],
            distance: 1000.,
            fov_degrees: 27.,
            position_bounds: [[-1000., 1000.]; 3],
            target_bounds: [[-1000., 1000.]; 3],
            position_rate: 1.,
            target_rate: 1.,
            fog: None,
        }),
        progress: SavedProgress {
            random_state: 1,
            tick: 100,
            ..SavedProgress::new(party)
        },
    }
}

#[test]
fn checkpoint_comparison_at_publication_preserves_all_state_except_setup_tick() {
    let expected = checkpoint_fixture(replay_party_source::fixture().2);
    let mut advanced = expected.clone();
    advanced.progress.tick += 1;
    assert_checkpoint(&advanced, &expected).unwrap();
    let corruptions: [fn(&mut FieldCheckpoint); 9] = [
        |s| {
            s.progress.event_records.insert(
                1,
                resonance_events::EventRecord {
                    value: 1,
                    extra: 0,
                    tick: 100,
                    level: None,
                    recorded_at: None,
                },
            );
        },
        |s| s.progress.random_state ^= 1,
        |s| {
            s.progress.gameplay_random.next_u32();
        },
        |s| s.progress.party.gald += 1,
        |s| s.position[0] += 1.,
        |s| s.camera.as_mut().unwrap().distance += 1.,
        |s| s.progress.tick -= 1,
        |s| s.played_ticks -= 1,
        |s| s.played_ticks += 1,
    ];
    for (case, corrupt) in corruptions.into_iter().enumerate() {
        let mut actual = expected.clone();
        corrupt(&mut actual);
        assert!(
            assert_checkpoint(&actual, &expected).is_err(),
            "accepted corruption {case}"
        );
    }
}

scenarios! {
    menu_waits_and_diagnostics_use_the_last_layout_of_the_active_screen(world = World::new()) {
        {
            use resonance_game::menu::{Menu, Page, Resources, script::Catalog};
            let (session, data, party) = replay_party_source::fixture();
            let checkpoint = SceneCheckpoint::Field(checkpoint_fixture(party));
            let mut menu = Menu::new(Page::Items, Some(checkpoint), false);
            menu.resources = Some(Arc::new(Resources {
                session, data: Arc::new(data), files: default(), scripts: Some(Catalog::stock()?),
            }));
            menu.prime_page()?;
            world.insert_resource(Clock::default());
            world.insert_resource(title::TitleMenu(menu));
            let focus = "menu::items_state::focus";
            let list = Event::menu_value(MenuPage::Items, focus, 1);
            let target = Event::menu_value(MenuPage::Items, focus, 2);
        } => [
            list.matches(world)?, !target.matches(world)?,
            !Event::menu_value(MenuPage::Items, "missing", 0).matches(world)?,
            !Event::menu_value(MenuPage::Main, focus, 1).matches(world)?,
            menu_observation(world, current_menu(world).unwrap())?["ui"][focus] => 1,
        ];
        // Only a published layout can change a completed frame.
        { world.resource_mut::<title::TitleMenu>().0.ui.set(focus, 2); } => [list.matches(world)?];
        { world.resource_mut::<title::TitleMenu>().0.prime_page()?; } => [
            !list.matches(world)?, target.matches(world)?, menu_state(world).contains(focus),
        ];
    }

    menu_command_matches_the_published_row_by_entry_key(world = World::new()) {
        {
            use resonance_game::menu::{Menu, Page};
            let key = "menu::main_state::selected";
            let mut menu = Menu::new(Page::Main, None, false);
            menu.ui.set(key, 1);
            menu.prime_page()?;
            let command = |row| Event::MenuCommand {
                key: key.into(), entry: menu.main_entry_key(row).unwrap().clone(),
            };
            let (first, second) = (command(0), command(1));
            world.insert_resource(title::TitleMenu(menu));
        } => [!first.matches(world)?, second.matches(world)?];
    }

    title_waits_probe_the_script_without_advancing_or_opening_a_slot(world = title_world()) {
        {
            let selector = title::selector_tests::selector(Some(r#"
                script menu;
                use game::paint;
                use game::title;
                use game::title::Destination;
                use game::ui;
                use game::ui::Action;
                pub task run() {
                    paint::frame(24.0, 32.0, 180.0, 90.0, false, false, paint::WindowStyle::Normal);
                    await ui::next_tick();
                    if ui::action() == Action::Confirm { title::launch(Destination::Load); }
                }
            "#))?;
            world.insert_resource(selector);
        } => [
            Event::Title.matches(world)?, Event::TitleLoad.matches(world)?,
            world.resource::<crate::Menu>().0.tick => 0, world.resource::<title::Selector>().ui().is_empty(),
            world.resource::<title::Selector>().draws(), !world.contains_resource::<title::TitleMenu>(),
        ];
    }

    title_selection_resets_only_for_scenarios_with_input(
        app = App::new(); (steps, selected) in [
            (Step::tap(Key::Interact).to_vec(), 0),
            (vec![Step::select(Event::TitleLoad, Key::Down)], 0),
            (vec![Step::AdvanceDialogue { until: Event::FieldReady, max_updates: 120 }], 0),
            (vec![Step::wait(Event::TitleTick { tick: 1000 }, 1001), Step::capture("title")], 1),
        ]
    ) {
        {
            let session = resonance_game::TitleSession { has_saves: true, ..default() };
            app.insert_resource(crate::Menu(session));
            app.insert_resource(title::selector_tests::prepared(None, None, session, &[])?);
            install_cursor(app, steps, None)?;
            let ui = app.world().resource::<title::Selector>().ui();
        } => [ui.get("menu::title_state::selected", -1) => selected];
    }

    dialogue_counts_toward_the_total_replay_budget(
        replay = CheckpointReplay::new(vec![Step::wait(Event::Title, 36_000); 4])
    ) {
        {
            replay.steps.push(Step::AdvanceDialogue { until: Event::Title, max_updates: 36_000 });
            replay.steps.push(Step::capture("complete"));
            replay.validate()?; // Exactly 180,000 updates.
            replay.steps.push(Step::hold([], 1));
        } => [replay.validate().unwrap_err().to_string().contains("recording limits")];
    }

    replay_input_releases_old_buttons_without_repeating_held_keys(world = World::new()) {
        {
            use bevy::input::{ButtonState, gamepad::RawGamepadEvent, keyboard::KeyboardInput};
            world.init_resource::<Messages<KeyboardInput>>();
            world.init_resource::<Messages<RawGamepadEvent>>();
            let switch = |world: &mut World, pad| {
                send_input(world, &[Key::Up, Key::Interact], &[Key::Down, Key::Interact], pad);
            };
            switch(world, None);
            let keys: Vec<_> = world.resource_mut::<Messages<KeyboardInput>>().drain()
                .map(|event| (event.key_code, event.state)).collect();
        } => [keys => [(KeyCode::ArrowUp, ButtonState::Released), (KeyCode::ArrowDown, ButtonState::Pressed)]];
        {
            let pad = world.spawn(Gamepad::default()).id();
            switch(world, Some(pad));
            let buttons: Vec<_> = world.resource_mut::<Messages<RawGamepadEvent>>().drain()
                .map(|event| match event {
                    RawGamepadEvent::Button(event) => (event.gamepad, event.button, event.value),
                    _ => panic!("unexpected controller event"),
                }).collect();
        } => [
            buttons => [(pad, GamepadButton::DPadUp, 0.), (pad, GamepadButton::DPadDown, 1.)],
            world.resource::<Messages<KeyboardInput>>().is_empty(),
        ];
    }
}

#[test]
fn scenario_has_one_ordered_input_and_capture_language() {
    let mut replay: CheckpointReplay = serde_json::from_value(serde_json::json!({
        "version":2,"steps":[
            {"do":"wait","until":{"kind":"field","field":"fields/test/checkpoint","free_control":true},"max_updates":120},
            {"do":"hold","keys":["menu"],"updates":1},
            {"do":"wait","until":{"kind":"menu","page":"main"},"max_updates":60},
            {"do":"wait","until":{"kind":"menu_settled","page":"main"},"max_updates":60},
            {"do":"wait","until":{"kind":"menu_command","key":"menu::main_state::selected","entry":"menus/test/log"},"max_updates":60},
            {"do":"wait","until":{"kind":"menu_screen","screen":"menus/test/log"},"max_updates":60},
            {"do":"capture","name":"main"}
        ]
    })).unwrap();
    replay.validate().unwrap();
    replay.steps.push(Step::capture("main"));
    assert!(replay.validate().is_err());
    assert!(
        serde_json::from_value::<CheckpointReplay>(serde_json::json!({
            "version":2,"steps":[],"presentation_advances":{"1":80}
        }))
        .is_err()
    );
}

#[test]
fn new_game_scenario_uses_the_same_events_and_controller_keys() {
    for scenario in [
        include_str!("../../../examples/scenarios/new-game.json"),
        include_str!("../../../examples/scenarios/field-route.json"),
        include_str!("../../../examples/scenarios/field-menus.json"),
        include_str!("../../../examples/scenarios/title-menus.json"),
    ] {
        let spec: CheckpointReplay = serde_json::from_str(scenario).unwrap();
        spec.prepare(true).unwrap();
        for step in spec.steps {
            if let Step::Hold { keys, .. } | Step::Wait { keys, .. } = step {
                assert!(keys.into_iter().all(|key| key.button().is_some()));
            }
        }
    }
}

fn replay_app(ready: bool) -> App {
    let mut app = App::new();
    app.add_plugins((MinimalPlugins, bevy::input::InputPlugin))
        .insert_resource(Time::<Fixed>::from_duration(UPDATE_STEP))
        .insert_resource(TimeUpdateStrategy::ManualDuration(Duration::ZERO))
        .init_resource::<Clock>()
        .insert_resource(crate::TitleActive)
        .insert_resource(crate::Menu(Default::default()))
        .insert_resource(crate::timing::Ready(ready));
    app
}

#[test]
fn benchmark_markers_observe_each_native_boundary_during_render_catch_up() {
    let output = tempfile::tempdir().unwrap();
    let mut app = replay_app(true);
    app.add_systems(
        FixedUpdate,
        |mut clock: ResMut<Clock>,
         mut menu: ResMut<crate::Menu>,
         mut input: ResMut<ScenarioInput>| {
            clock.0.advance();
            menu.0.tick += 1;
            input.acknowledge_input();
        },
    );
    let hold = |updates| Step::hold([], updates);
    let spec = CheckpointReplay::new(vec![
        hold(2),
        Step::capture("first"),
        hold(2),
        Step::capture("second"),
        hold(100),
    ]);
    install_benchmark_replay(
        &mut app,
        &spec,
        output.path(),
        Arc::new(AtomicBool::new(false)),
    )
    .unwrap();
    app.update();
    update(&mut app, UPDATE_STEP * 8);
    assert_eq!(app.world().resource::<crate::Menu>().0.tick, 8);
    assert_eq!(app.world().resource::<ScenarioInput>().updates, 8);
    drop(app); // Flush the marker writer without completing the scenario.
    let markers: Vec<serde_json::Value> = fs::read_to_string(output.path().join("markers.jsonl"))
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    assert_eq!(markers.len(), 2);
    for (marker, tick) in markers.iter().zip([2, 4]) {
        assert_eq!(marker["updates"], tick);
        assert_eq!(marker["scene"]["title"]["tick"], tick);
        assert_eq!(marker["boundary"], "fixed_post_update");
    }
}

fn update(app: &mut App, elapsed: Duration) {
    app.insert_resource(TimeUpdateStrategy::ManualDuration(elapsed));
    app.update();
}

type Sample = ([f32; 2], bool, bool);

#[derive(Resource, Default)]
struct Consumed {
    field: Vec<Sample>,
    world: Vec<Sample>,
}

/// Sample all three input owners together at the native clock boundary.
fn consume(
    ready: Res<crate::timing::Ready>,
    mut clock: ResMut<Clock>,
    mut menu: ResMut<crate::Menu>,
    mut pending: ResMut<crate::PendingInput>,
    mut field: ResMut<crate::field_view::Controls>,
    mut travel: ResMut<crate::overworld::Controls>,
    mut scenario: ResMut<ScenarioInput>,
    mut consumed: ResMut<Consumed>,
) {
    if !ready.0 {
        return;
    }
    clock.0.advance();
    menu.0.tick += 1;
    let title = pending.consume(clock.0);
    let field = field.consume();
    let travel = travel.consume();
    consumed
        .world
        .push((travel.travel.stick, travel.confirm, travel.travel.throttle));
    scenario.acknowledge_input();
    let accept = field.pressed(resonance_events::input::Button::Accept);
    consumed.field.push((field.direction, accept, title.accept));
}

fn input_fixture(gamepad: bool) -> Result<App> {
    let mut app = replay_app(false);
    app.init_resource::<crate::PendingInput>()
        .init_resource::<crate::field_view::Controls>()
        .init_resource::<Consumed>()
        .add_systems(
            FixedPreUpdate,
            (crate::gather_input, crate::field_view::gather_controls)
                .after(bevy::input::InputSystems),
        )
        .add_systems(FixedUpdate, consume);
    crate::overworld::install_controls(&mut app);
    let spec = CheckpointReplay::new(vec![
        Step::hold([Key::Up, Key::Interact], 1),
        Step::hold([Key::Up], 1),
        Step::hold([Key::Down], 1),
        Step::hold([], 1),
        Step::Wait {
            until: Event::TitleTick { tick: 6 },
            keys: vec![Key::Interact],
            tap_every: Some(2),
            max_updates: 2,
        },
        Step::capture("complete"),
    ]);
    spec.prepare(gamepad)?;
    let pad = gamepad.then(|| app.world_mut().spawn(Gamepad::default()).id());
    let mut steps = spec.steps;
    steps.retain(|step| !matches!(step, Step::Capture { .. }));
    install_cursor(&mut app, steps, pad)?;
    app.update();
    update(&mut app, UPDATE_STEP * 3);
    observe!(
        app.world().resource::<Consumed>().field.is_empty(),
        app.world().resource::<ScenarioInput>().updates => 0,
    );
    app.world_mut().resource_mut::<crate::timing::Ready>().0 = true;
    Ok(app)
}

#[test]
fn scenario_input_is_consumed_once_per_native_update_at_irregular_render_rates() -> Result<()> {
    let step = UPDATE_STEP;
    let irregular = [
        step / 2,
        Duration::ZERO,
        step - step / 2,
        step * 3,
        Duration::ZERO,
        step * 3,
    ];
    let expected = [
        ([0., 1.], true, true),
        ([0., 1.], false, false),
        ([0., -1.], false, false),
        ([0., 0.], false, false),
        ([0., 0.], true, true),
        ([0., 0.], false, false),
        ([0., 0.], false, false),
    ];
    for (gamepad, schedule) in [
        (false, &[step; 7][..]),
        (false, &irregular),
        (true, &irregular),
    ] {
        let mut app = input_fixture(gamepad)?;
        for &duration in schedule {
            update(&mut app, duration);
        }
        let input = app.world().resource::<ScenarioInput>();
        let consumed = app.world().resource::<Consumed>();
        assert!(
            input.complete() && input.updates == 6,
            "pad={gamepad}, schedule={schedule:?}"
        );
        assert_eq!(
            consumed.field, expected,
            "field, pad={gamepad}, schedule={schedule:?}"
        );
        assert_eq!(
            consumed.world, expected,
            "travel, pad={gamepad}, schedule={schedule:?}"
        );
    }
    Ok(())
}

fn title_world() -> World {
    let mut world = World::new();
    world.insert_resource(crate::TitleActive);
    world.insert_resource(crate::Menu(default()));
    world
}

scenarios! {
    scenario_wait_repeats_input_and_checks_its_event_at_the_deadline(world = title_world()) {
        {
            let step = Step::Wait {
                until: Event::TitleTick { tick: 10 },
                keys: vec![Key::Interact], tap_every: Some(2), max_updates: 4,
            };
        } => [
            step.input(world, 0)? => Some(&[Key::Interact][..]),
            step.input(world, 1)? => Some(&[][..]),
            step.input(world, 2)? => Some(&[Key::Interact][..]),
            step.input(world, 4).is_err(),
        ];
        { world.resource_mut::<crate::Menu>().0.tick = 10; } => [step.input(world, 4)?.is_none()];
    }

    dialogue_advance_observes_events_and_the_shared_update_budget(world = title_world()) {
        {
            let mut replay: CheckpointReplay = serde_json::from_value(serde_json::json!({
                "version":2,"steps":[
                    {"do":"advance_dialogue","until":{"kind":"title_tick","tick":10},"max_updates":4},
                    {"do":"capture","name":"complete"}
                ]
            }))?;
            replay.validate()?;
        } => [replay.steps[0].input(world, 0)? => Some(&[][..]), replay.steps[0].input(world, 4).is_err()];
        { world.resource_mut::<crate::Menu>().0.tick = 10; } => [replay.steps[0].input(world, 4)?.is_none()];
        {
            replay.steps[0] = Step::AdvanceDialogue {
                until: Event::Dialogue { contains: String::new() }, max_updates: 4,
            };
        } => [replay.validate().is_err()];
        {
            replay.steps[0] = Step::AdvanceDialogue { until: Event::Title, max_updates: 36_001 };
        } => [replay.validate().unwrap_err().to_string().contains("duration")];
    }
}

#[test]
fn dialogue_advance_waits_for_reveal_and_natural_voice_completion() {
    use resonance_events::dialogue::{ResolvedMessage, TextToken};
    let mut world = resonance_events::GameWorld::default();
    world
        .show_notice(
            ResolvedMessage {
                tokens: vec![
                    TextToken::Control {
                        opcode: 9,
                        value: 7,
                    },
                    TextToken::Text {
                        text: "Spoken".into(),
                    },
                ],
            },
            0,
        )
        .unwrap();
    let request = world.dialogue[&0].clone();
    let mut page = resonance_game::dialogue::DialoguePlayer::new(&request, 1)
        .unwrap()
        .with_voice_durations(Arc::new([(7, 80)].into()));
    assert!(!dialogue_can_advance(&page, Some(&request)));
    for _ in 0..30 {
        page.step(false, false).unwrap();
    }
    assert!(page.fully_revealed());
    assert!(!page.voice_finished());
    assert!(!dialogue_can_advance(&page, Some(&request)));
    for _ in 0..80 {
        page.step(false, false).unwrap();
    }
    assert!(dialogue_can_advance(&page, Some(&request)));
    assert!(!dialogue_can_advance(&page, None));
    page.persistent = true;
    assert!(!dialogue_can_advance(&page, Some(&request)));
    page.persistent = false;
    page.step(true, false).unwrap();
    assert!(!dialogue_can_advance(&page, Some(&request)));
}
