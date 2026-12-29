use super::*;
use crate::saves::title::selector_tests;

fn fixture() -> App {
    let mut app = App::new();
    app.add_message::<AppExit>();
    app.insert_resource(crate::diagnostics::Diagnostics(
        resonance_content::diagnostics::Diagnostics::new(true),
    ));
    app.add_plugins((MinimalPlugins, AssetPlugin::default()))
        .insert_resource(bevy::time::TimeUpdateStrategy::ManualDuration(
            Duration::ZERO,
        ))
        .init_resource::<Ready>()
        .init_resource::<RenderReady>()
        .init_resource::<FieldAssets>()
        .init_resource::<movie::Playback>()
        .init_resource::<boot::Playback>()
        .init_resource::<PendingInput>()
        .init_resource::<audio::MenuSounds>()
        .init_resource::<Assets<GameAudio>>()
        .insert_resource(PendingAudio(None))
        .insert_resource(Clock(PresentationClock::new(2365)))
        .insert_resource(Menu(TitleSession::default()))
        .insert_resource(selector_tests::selector(None).unwrap())
        .insert_resource(Replay(Some(
            serde_json::from_str(include_str!(
                "../../../../tools/oracle/cases/native-navigation.json"
            ))
            .unwrap(),
        )))
        .insert_resource(Art {
            manifest: Vec::new(),
            images: Vec::new(),
        })
        .insert_resource(RunOptions {
            presentation_start: Some(2365),
            record_title_ticks: 1000,
            ..crate::test_support::run_options("")
        })
        .add_systems(
            FixedUpdate,
            (
                advance_clock,
                boot::advance,
                crate::advance.run_if(not(resource_exists::<new_game::Request>)),
            )
                .chain(),
        )
        .add_systems(Update, (prepare, start_audio).chain());
    app
}

fn assert_frozen(app: &mut App, ticks: usize) {
    let initial = (
        app.world().resource::<Clock>().0.tick(),
        app.world().resource::<Menu>().0.tick,
    );
    for _ in 0..ticks {
        app.world_mut().run_schedule(FixedUpdate);
        app.update();
        assert_eq!(
            (
                app.world().resource::<Clock>().0.tick(),
                app.world().resource::<Menu>().0.tick,
            ),
            initial,
            "preparation consumed gameplay or presentation time"
        );
    }
}

#[test]
fn loading_duration_does_not_change_replay_or_presentation_clock() {
    for delay in [1, 75, 260] {
        let mut app = fixture();
        assert_frozen(&mut app, delay);
        app.world_mut().resource_mut::<FieldAssets>().ready = true;
        assert_frozen(&mut app, delay);
        // A missing overlay still prevents playback after meshes and pipelines
        // are ready. This handle has no I/O request or device behind it.
        app.world_mut()
            .resource_mut::<Art>()
            .images
            .push(TitleImage::default());
        app.world()
            .resource::<RenderReady>()
            .0
            .store(true, Ordering::Release);
        assert_frozen(&mut app, delay);
        app.world_mut().resource_mut::<Art>().images.clear();
        app.update();
        assert!(app.world().resource::<Ready>().0);
        assert_eq!(app.world().resource::<Menu>().0.tick, 0);
        assert_eq!(app.world().resource::<Clock>().0.tick(), 2365);
        let mut changes = Vec::new();
        for tick in 1..=968 {
            let selected = selector_tests::sample(app.world(), "selected");
            app.world_mut().run_schedule(FixedUpdate);
            let state = &app.world().resource::<Menu>().0;
            if selector_tests::sample(app.world(), "selected") != selected {
                changes.push(tick);
            }
            assert_eq!(state.tick, tick);
            let clock = app.world().resource::<Clock>().0;
            assert_eq!(clock.tick(), 2365 + tick);
        }
        // These changes and final state are independently observed in Dolphin.
        assert_eq!(changes, [912, 943, 947]);
        assert_eq!(selector_tests::sample(app.world(), "selected"), 0);
        assert_eq!(selector_tests::sample(app.world(), "pulse"), 111);
        // An interactive title can request New Game before loading can start.
        app.insert_resource(new_game::Request(None));
        assert_frozen(&mut app, delay);
    }
}

#[test]
fn title_repeats_down_without_another_button_press() -> Result<()> {
    let mut app = fixture();
    app.insert_resource(selector_tests::selector(Some(
        r#"
        script menu;
        use game::title;
        use game::ui;
        use game::ui::Action;
        use menu::title_state;
        pub task run() {
            while true {
                await ui::next_tick();
                let down = ui::button(Action::Down);
                if ui::action() == Action::Down && title::sample().down && down.held {
                    title_state::selected = title::sample().tick;
                }
                if down.pressed { title_state::pulse = title::sample().tick; }
            }
        }
        "#,
    ))?);
    app.world_mut().resource_mut::<Ready>().0 = true;
    for _ in 1..=947 {
        app.world_mut().run_schedule(FixedUpdate);
    }
    // The navigation replay holds Down from tick 912 through tick 947.
    assert_eq!(selector_tests::sample(app.world(), "selected"), 947);
    assert_eq!(selector_tests::sample(app.world(), "pulse"), 912);
    Ok(())
}

#[test]
fn recorder_preparation_and_static_readbacks_consume_no_ticks() {
    let mut app = fixture();
    app.world_mut().resource_mut::<Ready>().0 = true;
    app.world_mut().run_schedule(FixedUpdate);
    assert_eq!(app.world().resource::<Menu>().0.tick, 1);
    assert_eq!(app.world().resource::<Clock>().0.tick(), 2366);
    for _ in 0..128 {
        app.update();
    }
    assert_eq!(app.world().resource::<Menu>().0.tick, 1);
    assert_eq!(app.world().resource::<Clock>().0.tick(), 2366);
}

#[test]
fn startup_counts_authored_frames_and_releases_title_input_after_completion() {
    let mut app = fixture();
    app.world_mut().resource_mut::<Ready>().0 = true;
    app.world_mut().resource_mut::<boot::Playback>().logos =
        Some(crate::test_support::boot_logos());
    app.world_mut().resource_mut::<movie::Playback>().active = true;
    // An earlier press must not remain queued until the Namco skip window.
    app.world_mut()
        .resource_mut::<PendingInput>()
        .pressed
        .accept = true;
    for _ in 0..976 {
        app.world_mut().run_schedule(FixedUpdate);
        assert_eq!(app.world().resource::<Menu>().0.tick, 0);
    }
    assert!(!app.world().resource::<boot::Playback>().active());
    assert_eq!(app.world().resource::<Clock>().0.tick(), 2365 + 976);
    assert_frozen(&mut app, 100); // Movie has not prebuffered yet.
    app.world_mut().resource_mut::<movie::Playback>().active = false;
    app.world_mut().resource_mut::<Replay>().0 = None;
    app.insert_resource(selector_tests::revealed(0));
    app.world_mut().resource_mut::<PendingInput>().pressed.down = true;
    app.world_mut().run_schedule(FixedUpdate);
    assert_eq!(
        selector_tests::sample(app.world(), "selected"),
        1,
        "completed startup consumed the title's navigation press"
    );
    assert_eq!(app.world().resource::<Clock>().0.tick(), 2365 + 977);
}
