#[path = "../../game/tests/common/menu_fixture.rs"]
mod source;
use resonance_content::{library::Library, session::SessionData, skit::document};
use resonance_events::{
    EventRuntime, GameWorld, Outcome, ResourceLibrary, authored::native_declarations,
};
use std::sync::Arc;
use symphonia_script::{NativeCall, Program};

fn compile(source: &str) -> Arc<Program> {
    let mut sources = resonance_script_content::modules();
    sources.insert("test".into(), format!("script field;\n{source}"));
    Arc::new(
        symphonia_script_compiler::compile("test", &sources, &native_declarations())
            .unwrap()
            .program,
    )
}

fn runtime() -> EventRuntime {
    runtime_with(ResourceLibrary::default())
}

fn runtime_with(resources: ResourceLibrary) -> EventRuntime {
    // A legacy event remains suspended while authored foreground work uses another slot.
    let words = [
        4,
        0,
        0,
        0,
        0,
        0x3000,
        0x4000,
        5,
        0x3000,
        0x4000,
        0x2000 | NativeCall::YieldCommand as u16,
        0x20ff,
    ];
    let program = Arc::new(
        Program::decode(
            &words
                .into_iter()
                .flat_map(u16::to_be_bytes)
                .collect::<Vec<_>>(),
        )
        .unwrap(),
    );
    let mut world = GameWorld::default();
    world.input_enabled = true;
    EventRuntime::with_state(program, Arc::new(resources), world, Default::default()).unwrap()
}

#[test]
fn typed_templates_expand_in_rust_and_wait_for_their_notice() {
    let program = compile(
        r#"
        use game::field;
        use game::text;
        use game::story;
        use game::characters::Character;
        use game::items::Item;
        asset Lloyd: Character = "characters/test-1";
        asset AppleGel: Item = "items/test-007";
        message found(who: text::Character, item: text::Item, count: i32) = "{who} found {count} {item}.";
        pub task main() {
            let who = text::character(Lloyd);
            let item = text::item(AppleGel);
            let body = found(who, item, -2);
            await field::notice(body);
            story::set_flag(42, true);
        }
    "#,
    );
    let (_root, library) = source::library_with(|_| Ok(())).unwrap();
    let mut runtime = runtime_with(ResourceLibrary {
        library: Some(library),
        actor_names: [(1, "Default Lloyd".into())].into(),
        text: Arc::new(resonance_content::session::GameText {
            characters: [(source::character(1), "Lloyd".into())].into(),
            items: [(source::item(7), "Apple Gels".into())].into(),
            ..Default::default()
        }),
        ..Default::default()
    });
    runtime.start_authored(program, "test::main", &[]).unwrap();
    runtime.step().unwrap();
    let notice = runtime.world.dialogue.values().next().unwrap();
    let text = notice
        .body
        .tokens
        .iter()
        .map(|token| match token {
            resonance_events::dialogue::TextToken::Text { text } => text.as_str(),
            _ => panic!("template should resolve to ordinary literal dialogue"),
        })
        .collect::<String>();
    assert_eq!(text, "Lloyd found -2 Apple Gels.");
    assert!(!runtime.player_has_control());
    assert!(!runtime.world.event_flags.contains(&42));
    notice.operation.complete(None).unwrap();
    for _ in 0..2 {
        runtime.step().unwrap();
    }
    assert!(runtime.world.event_flags.contains(&42));
    assert!(runtime.player_has_control());

    let mut sources = resonance_script_content::modules();
    sources.insert(
        "test".into(),
        "script field; use game::text; pub task main() { let item = text::item(-1); }".into(),
    );
    let error = symphonia_script_compiler::compile("test", &sources, &native_declarations())
        .unwrap_err()
        .to_string();
    assert!(error.contains("game::items::Item"), "{error}");
}

#[test]
fn compiled_field_branch_and_wait_share_the_existing_event_dispatcher() {
    let program = compile(
        r#"
        use game::field;
        use game::story;
        const CustomFlag: i32 = 65535;
        pub task main() {
            if (!story::flag(CustomFlag)) {
                story::set_flag(41, true);
                await field::wait_ticks(0ticks);
                story::set_flag(43, true);
                await field::wait_ticks(2ticks);
                story::set_flag(CustomFlag, true);
            }
        }
    "#,
    );
    let mut runtime = runtime();
    runtime
        .start_authored(program.clone(), "test::main", &[])
        .unwrap();
    runtime.step().unwrap();
    assert_eq!(
        runtime
            .world
            .event_flags
            .iter()
            .copied()
            .collect::<Vec<_>>(),
        [41, 43]
    );
    assert_eq!(runtime.active_instances(), 2);
    runtime.step().unwrap();
    assert!(!runtime.world.event_flags.contains(&u16::MAX));
    runtime.step().unwrap();
    assert!(runtime.world.event_flags.contains(&u16::MAX));
    assert!(runtime.player_has_control());
    assert!(!runtime.main_finished());
    runtime.start_authored(program, "test::main", &[]).unwrap();
    runtime.step().unwrap();
    assert!(runtime.player_has_control());
    runtime.step().unwrap();
    assert!(runtime.main_finished());
    assert_eq!(runtime.active_instances(), 0);
}

#[test]
fn authored_portraits_combine_imported_speech_named_blinks_and_manual_layers() -> anyhow::Result<()>
{
    use resonance_content::skit::{
        PortraitAsset,
        document::{self, portraits},
    };
    use serde_json::json;

    let key = portraits::Key::new("portraits/test/idle")?;
    let (_root, library) = source::library_with(|root| {
        source::write(
            root,
            &key.entry_path(),
            &json!({
                "images":[
                    {"name":"base", "image":"portraits/test/idle/base.ktx2", "size":[16,8]},
                    {"name":"open", "image":"portraits/test/idle/open.ktx2", "size":[8,8]},
                    {"name":"closed", "image":"portraits/test/idle/closed.ktx2", "size":[8,8]},
                    {"name":"smile", "image":"portraits/test/idle/smile.ktx2", "size":[8,8]}
                ],
                "tracks":{"blink":{"frames":[
                    {"duration_ticks":2,"layer":{"image":"closed","position":[0,0]}},
                    {"duration_ticks":1,"layer":{"image":"open","position":[0,0]}}
                ]}}
            }),
        )?;
        source::write(root, portraits::PATH, &json!({"851968":key}))?;
        source::write(
            root,
            portraits::TRACKS,
            &json!({"0":{
                "tracks":[
                    [{"image":1,"position":[0,0],"ticks":0}],
                    [{"image":2,"position":[8,0],"ticks":0},{"image":1,"position":[8,0],"ticks":0}],
                    []
                ],
                "repeat":[true,true,false]
            }}),
        )
    })?;
    let mut catalog = document::capture(&mut library.snapshot(), &|| false)?;
    let pose = catalog.portrait_catalogue.get(&key)?;
    catalog.portraits.insert(
        catalog.portrait_handle(&key)?,
        PortraitAsset {
            size: pose.images[0].size,
            scale: [1; 2],
            images: pose.images.clone(),
            tracks: pose.tracks.clone(),
        },
    );
    let mut runtime = runtime_with(ResourceLibrary {
        library: Some(library),
        skits: Some(Arc::new(catalog)),
        ..Default::default()
    });
    runtime.world.skit = Some(Default::default());
    let program = compile(
        r#"
        use game::field;
        use game::portraits;
        asset Face: portraits::Portrait = "portraits/test/idle";
        pub task main() {
            let left = portraits::create(Face, 100.0, 100.0);
            let right = portraits::create(Face, 300.0, 100.0);
            portraits::talking(left, true);
            portraits::talking(right, true);
            portraits::track(left, "blink");
            await field::next_update();
            portraits::layer(left, "smile", 8, 0);
            await field::wait_ticks(2ticks);
            portraits::talking(left, false);
        }
    "#,
    );
    runtime.start_authored(program, "test::main", &[])?;
    runtime.step()?;
    // The smile persists through the blink until talking releases the mouth.
    for (eye, mouth, other) in [(2, 3, 2), (2, 3, 1), (1, 3, 2), (1, 1, 1), (1, 2, 2)] {
        runtime.step()?;
        let actors = &runtime.world.skit.as_ref().unwrap().portraits;
        let left = &actors[&0].tiles;
        assert_eq!((left[0].image, left[1].image), (eye, mouth));
        assert_eq!(actors[&1].tiles[1].image, other);
    }
    Ok(())
}

#[test]
fn authored_story_flags_reject_ids_outside_save_storage() {
    for id in [-1, 65536] {
        let program = compile(&format!(
            "use game::story; pub task main() {{ story::set_flag({id}, true); }}"
        ));
        let mut runtime = runtime();
        runtime.start_authored(program, "test::main", &[]).unwrap();
        assert!(format!("{:#}", runtime.step().unwrap_err()).contains("invalid story flag ID"));
    }
}

#[test]
fn authored_utf8_notice_uses_real_dialogue_and_cancels_late_completion() {
    let mut runtime = runtime();
    let program = compile(
        r#"
        use game::field;
        use game::story;
        pub task main() {
            let child = spawn nested();
            await child;
            story::set_flag(42, true);
        }
        task nested() {
            let child = spawn prompt();
            await child;
        }
        task prompt() {
            await field::notice("Café — コレット");
            story::set_flag(43, true);
        }
    "#,
    );
    let handle = runtime.start_authored(program, "test::main", &[]).unwrap();
    runtime.step().unwrap();
    let notice = runtime.world.dialogue.values().next().unwrap();
    let operation = notice.operation.clone();
    let resonance_events::dialogue::TextToken::Text { text } = &notice.body.tokens[0] else {
        panic!("missing text")
    };
    assert_eq!(text, "Café — コレット");
    runtime.cancel_authored(handle).unwrap();
    assert_eq!(operation.progress().outcome, Some(Outcome::Cancelled));
    assert!(operation.complete(None).is_err());
    assert!(runtime.world.dialogue.is_empty());
    assert!(runtime.player_has_control());
    runtime.step().unwrap();
    assert!(!runtime.world.event_flags.contains(&42));
    assert!(!runtime.world.event_flags.contains(&43));
    assert!(!runtime.main_finished());
}

#[test]
fn dialogue_completion_resumes_the_authored_caller_without_an_extra_service_wait() {
    let mut runtime = runtime();
    let program = compile(
        r#"
        use game::field;
        use game::story;
        pub task main() {
            await field::notice("Ready.");
            story::set_flag(42, true);
        }
    "#,
    );
    runtime.start_authored(program, "test::main", &[]).unwrap();
    runtime.step().unwrap();
    runtime
        .world
        .dialogue
        .values()
        .next()
        .unwrap()
        .operation
        .complete(None)
        .unwrap();
    runtime.step().unwrap();
    assert!(runtime.world.event_flags.contains(&42));
    assert!(runtime.player_has_control());
}

#[test]
fn concurrent_children_join_fixed_results_in_the_existing_stable_slot_order() {
    let program = compile(
        r#"
        use game::field;
        use game::story;
        struct Pair { x: i32, y: i32 }
        pub task main() {
            let slow = spawn work(2ticks, 10);
            let fast = spawn work(1ticks, 20);
            let a = await slow;
            let b = await fast;
            if (a.x + b.x == 30 && a.y + b.y == 32) { story::set_flag(42, true); }
        }
        task work(duration: ticks, value: i32) -> Pair {
            await field::wait_ticks(duration);
            return Pair { x: value, y: value + 1 };
        }
    "#,
    );
    let mut runtime = runtime();
    runtime.start_authored(program, "test::main", &[]).unwrap();
    for active in [4, 3, 2] {
        runtime.step().unwrap();
        assert_eq!(runtime.active_instances(), active);
        assert!(!runtime.world.event_flags.contains(&42));
    }
    runtime.step().unwrap();
    assert!(runtime.world.event_flags.contains(&42));
    assert!(runtime.player_has_control());
    assert_eq!(runtime.active_instances(), 1);
}

#[test]
fn parent_completion_cancels_queued_and_running_unjoined_children() {
    let program = compile(
        r#"
        use game::field;
        use game::story;
        pub task main() { spawn prompt(); }
        pub task delayed() { spawn prompt(); await field::next_update(); }
        task prompt() {
            story::set_flag(41, true);
            await field::notice("Waiting.");
            story::set_flag(42, true);
        }
    "#,
    );
    let mut runtime = runtime();
    runtime
        .start_authored(program.clone(), "test::main", &[])
        .unwrap();
    runtime.step().unwrap();
    assert!(!runtime.world.event_flags.contains(&41));
    assert!(runtime.player_has_control());
    runtime
        .start_authored(program, "test::delayed", &[])
        .unwrap();
    runtime.step().unwrap();
    let operation = runtime
        .world
        .dialogue
        .values()
        .next()
        .unwrap()
        .operation
        .clone();
    assert!(runtime.world.event_flags.contains(&41));
    runtime.step().unwrap();
    assert_eq!(operation.progress().outcome, Some(Outcome::Cancelled));
    assert!(!runtime.world.event_flags.contains(&42));
    assert!(runtime.world.dialogue.is_empty());
    assert!(runtime.player_has_control());
    assert_eq!(runtime.active_instances(), 1);
}

#[test]
fn a_child_fault_retires_its_parent_and_sibling_operations() -> anyhow::Result<()> {
    let program = compile(
        r#"
        use game::field;
        use game::story;
        asset Map: field::Field = "fields/test";
        pub task main(travel: bool) {
            let sibling = spawn prompt();
            let broken = spawn fail(travel);
            await broken;
            await sibling;
            story::set_flag(42, true);
        }
        task prompt() { await field::notice("Waiting."); }
        task fail(travel: bool) {
            await field::next_update();
            if travel { await field::change(Map, 0, 0, 0, 0); }
            let zero = 0;
            let result = 1 / zero;
        }
    "#,
    );
    let (_root, library) = source::library_with(|_| Ok(()))?;
    // Both VM errors and transfers that fail after suspension retire the tree.
    for (travel, expected) in [
        (0, "division by zero"),
        (1, "door actor has no prepared model"),
    ] {
        let mut runtime = runtime_with(ResourceLibrary {
            library: Some(library.clone()),
            doors: vec![resonance_content::field::Door {
                bone: 1,
                position: [0.; 3],
                approach: [0.; 3],
                heading: 0.,
                pull: false,
                angle: 90.,
            }],
            ..Default::default()
        });
        runtime.world.controlled_actor = 1;
        runtime
            .world
            .insert_actor(1, resonance_events::Actor::new(1, [0.; 3]));
        runtime.start_authored(program.clone(), "test::main", &[travel.into()])?;
        runtime.step().unwrap();
        let operation = runtime
            .world
            .dialogue
            .values()
            .next()
            .unwrap()
            .operation
            .clone();
        let error = runtime.step().unwrap_err();
        assert!(format!("{error:#}").contains(expected), "{error:#}");
        assert_eq!(operation.progress().outcome, Some(Outcome::Cancelled));
        assert!(operation.complete(None).is_err());
        assert!(runtime.world.dialogue.is_empty());
        assert!(!runtime.world.event_flags.contains(&42));
        assert_eq!(runtime.active_instances(), 1);
    }
    Ok(())
}

#[test]
fn joining_consumes_the_child_handle() {
    let program = compile(
        r#"
        pub task main() {
            let child = spawn done();
            await child;
            await child;
        }
        task done() {}
    "#,
    );
    let mut runtime = runtime();
    runtime.start_authored(program, "test::main", &[]).unwrap();
    runtime.step().unwrap();
    let error = runtime.step().unwrap_err();
    assert!(format!("{error:#}").contains("already joined"));
    assert_eq!(runtime.active_instances(), 1);
}

#[test]
fn authored_state_survives_field_retirement_without_retaining_a_vm() {
    let script = compile("state visits: i32 = 0; pub task main() { visits += 1; }");
    let mut first = runtime();
    first
        .start_authored(script.clone(), "test::main", &[])
        .unwrap();
    first.step().unwrap();
    assert_eq!(
        first.world.script_state["test::visits"]
            .as_scalar()
            .unwrap(),
        1
    );

    let (mut world, memory) = first.persistent_state().unwrap().into_world();
    world.input_enabled = true;
    let legacy = Arc::new(Program::decode(&[0, 4, 0, 0, 0, 0, 0, 0, 0x20, 0xff]).unwrap());
    let mut second =
        EventRuntime::with_state(legacy, Arc::new(ResourceLibrary::default()), world, memory)
            .unwrap();
    second.start_authored(script, "test::main", &[]).unwrap();
    second.step().unwrap();
    assert_eq!(
        second.world.script_state["test::visits"]
            .as_scalar()
            .unwrap(),
        2
    );
}

#[test]
fn suspended_actor_handles_cannot_interact_with_a_replacement() {
    let program = compile(
        r#"
        use game::actors;
        use game::field;
        pub task main() {
            let actor = actors::controlled();
            await field::wait_ticks(1ticks);
            await actors::interact(actor);
        }
    "#,
    );
    let mut runtime = runtime();
    runtime.world.controlled_actor = 1;
    runtime
        .world
        .insert_actor(1, resonance_events::Actor::new(1, [0.; 3]));
    runtime.start_authored(program, "test::main", &[]).unwrap();
    runtime.step().unwrap();
    runtime
        .world
        .insert_actor(1, resonance_events::Actor::new(1, [10.; 3]));
    let error = format!("{:#}", runtime.step().unwrap_err());
    assert!(error.contains("actor handle is stale"), "{error}");
    assert!(runtime.world.actors[&1].visible);
}

#[test]
fn memory_circle_unlock_requires_confirmation_and_cancellation_releases_both_windows() {
    let source = include_str!("../../../scripts/field/memory.sym")
        .strip_prefix("script field;")
        .unwrap();
    let program = compile(source);
    let text = |text: &str| {
        vec![resonance_content::font::TextSpan::Text {
            text: text.into(),
            color: 0,
        }]
    };
    let gem = resonance_content::items::Key::new("items/memory-gem").unwrap();
    let (_root, library) = source::library_with(|root| {
        source::write(
            root,
            &gem.entry_path(),
            &serde_json::json!({"category":"article","characters":"all","stack_limit":20}),
        )
    })
    .unwrap();
    let data =
        resonance_content::session::SessionData::load(&source::files(&library).unwrap()).unwrap();
    let party = resonance_events::party::Party::new(&data, Default::default()).unwrap();
    let mut runtime = runtime_with(ResourceLibrary {
        library: Some(library),
        session_data: Some(Arc::new(data)),
        memory_circle_text: resonance_events::MemoryCircleText {
            unlock: text("Unlock?\nYes\nNo"),
            no_gem: text("No memory gems."),
            ..Default::default()
        },
        ..Default::default()
    });
    runtime.world.party = Some(party);
    runtime.world.save_points.push(resonance_events::SavePoint {
        actor: 0,
        position: [0.; 3],
        resource: 0,
        born: 0,
        active: false,
        unlock_flag: Some(851),
        glow_scale: 0.08,
    });
    let task = runtime
        .start_authored(program.clone(), "test::unlock", &[0.into()])
        .unwrap();
    runtime.step().unwrap();
    runtime.cancel_authored(task).unwrap();
    assert!(runtime.world.dialogue.is_empty());
    assert!(runtime.world.choices.is_empty());
    assert!(runtime.player_has_control());
    assert!(!runtime.world.event_flags.contains(&851));

    use resonance_events::dialogue::ChoiceExit::{Cancel, Confirm, Timeout};
    // Choice stores zero-based message lines: Yes is line 1, No is line 2.
    for (reason, line, gems, unlocked) in [
        (Cancel, 1, 1, false),
        (Confirm, 2, 1, false),
        (Timeout, 1, 1, false),
        (Confirm, 1, 0, false),
        (Confirm, 1, 1, true),
    ] {
        runtime
            .world
            .party
            .as_mut()
            .unwrap()
            .items
            .insert(gem.clone(), gems);
        runtime
            .start_authored(program.clone(), "test::unlock", &[0.into()])
            .unwrap();
        runtime.step().unwrap();
        let choice = runtime.world.choices.get_mut(&0).unwrap();
        choice.selection.lines_mut().unwrap().selected_line = line;
        choice.finish(reason).unwrap();
        runtime.world.dialogue[&0].operation.complete(None).unwrap();
        runtime.step().unwrap();
        if gems == 0 {
            assert!(!runtime.player_has_control());
            runtime.world.dialogue[&0].operation.complete(None).unwrap();
            runtime.step().unwrap();
        }
        assert!(runtime.player_has_control());
        assert_eq!(runtime.world.event_flags.contains(&851), unlocked);
        assert_eq!(
            runtime
                .world
                .party
                .as_ref()
                .unwrap()
                .items
                .get(&gem)
                .copied()
                .unwrap_or(0),
            gems - u8::from(unlocked)
        );
    }
}

fn basic_party_runtime() -> anyhow::Result<(tempfile::TempDir, EventRuntime)> {
    let (root, library) = source::library_with(|_| Ok(()))?;
    let data = SessionData::load(source::files(&library)?.as_ref())?;
    Ok((root, party_runtime(library, data)?))
}

fn party_runtime(library: Library, data: SessionData) -> anyhow::Result<EventRuntime> {
    let party = resonance_events::party::Party::new(&data, Default::default())?;
    let mut runtime = runtime_with(ResourceLibrary {
        skits: Some(Arc::new(document::capture(
            &mut library.snapshot(),
            &|| false,
        )?)),
        library: Some(library),
        menu_data: data.rules.clone(),
        session_data: Some(Arc::new(data)),
        ..Default::default()
    });
    runtime.world.party = Some(party);
    Ok(runtime)
}

#[test]
fn authored_camera_follows_an_actor_and_waits_for_the_view_to_settle() {
    let program = compile(
        r#"
        use game::actors;
        use game::camera;
        use game::story;
        pub task main() {
            camera::set_target_actor(actors::controlled());
            await camera::wait();
            camera::set_target_offset(0, 6, 9);
            camera::set_orbit(320, 0, 15, 700);
            camera::set_bound(camera::Bound::PositionMinX, -450);
            camera::set_flag(camera::Flag::AnchorToActor, true);
            camera::set(camera::Property::FovHundredths, 3201);
            let previous = camera::set(camera::Property::FovHundredths, 3250);
            camera::set_fog(true, 400, 900, 12, 34, 56);
            await camera::wait();
            story::set_flag(43, previous == 3201 && camera::get(camera::Property::FovHundredths) == 3250
                && camera::flag(camera::Flag::Follow)
                && camera::measure(camera::Measurement::Distance) == 700);
            camera::set(camera::Property::TargetRate, 8);
            camera::set_bound(camera::Bound::TargetMinX, 84);
            await camera::wait();
            story::set_flag(44, true);
            camera::set(camera::Property::PositionRate, 16);
            camera::set_orbit(320, 0, 15, 710);
            await camera::wait();
            story::set_flag(45, true);
        }
    "#,
    );
    let mut runtime = runtime();
    // A scenario can leave a path active and a camera staged for the next field.
    let rig = runtime.world.field_camera.get_or_insert_default();
    rig.start_path();
    let mut entry = resonance_events::camera::EntryCamera::following(12);
    entry.camera.fov_degrees = 40.;
    rig.entry = Some(entry);
    runtime.world.controlled_actor = 37;
    runtime
        .world
        .insert_actor(37, resonance_events::Actor::new(1, [4., -5., 20.]));
    runtime.start_authored(program, "test::main", &[]).unwrap();
    runtime.step().unwrap();
    runtime.step().unwrap();
    // The target command alone must take control, before the orbit is set.
    assert_eq!(runtime.world.field_camera.as_ref().unwrap().target[0], 4.);
    runtime.step().unwrap();
    runtime.step().unwrap();
    let rig = runtime.world.field_camera.as_ref().unwrap();
    let camera = rig.current();
    let staged = &rig.entry.as_ref().unwrap().camera;
    assert_eq!(staged.actor, 12);
    assert_eq!(staged.fov_degrees, 40.);
    assert_eq!(camera.fov_degrees, 32.5);
    assert_eq!(camera.actor, 37);
    assert_eq!(camera.offset, [0., 6., 9.]);
    assert_eq!(camera.position_bounds[0][0], -450.);
    assert_eq!(camera.fog.as_ref().unwrap().color, [12, 34, 56]);
    assert!(!runtime.world.event_flags.contains(&43));
    runtime.step().unwrap();
    assert!(!runtime.world.event_flags.contains(&43));
    runtime.step().unwrap();
    assert!(runtime.world.field_camera.as_ref().unwrap().settled());
    assert!(!runtime.world.event_flags.contains(&43));
    runtime.step().unwrap();
    assert!(runtime.world.event_flags.contains(&43));
    runtime.step().unwrap();
    // Increasing the target's lower bound eases from 4 toward 84 at rate 8.
    assert_eq!(runtime.world.field_camera.as_ref().unwrap().target[0], 14.);
    assert!(!runtime.world.event_flags.contains(&44));
    let mut at_resume = |flag| {
        for _ in 0..80 {
            runtime.step().unwrap();
            if runtime.world.event_flags.contains(&flag) {
                let rig = runtime.world.field_camera.as_ref().unwrap();
                return (rig.target[0], rig.distance);
            }
        }
        panic!("camera never resumed at flag {flag}");
    };
    assert_eq!(at_resume(44).0, 84.);
    // The radius changes by less than one unit per update from the very start.
    assert!(at_resume(45).1 > 709.);
}

#[test]
fn typed_levels_do_not_interpret_negative_targets_as_party_averages() -> anyhow::Result<()> {
    let program = compile(
        r#"
        use game::party;
        asset Other: game::characters::Character = "characters/test-2";
        pub task main() {
            party::raise_level(party::leader(), 2);
            if party::add_member(Other) { party::raise_level(Other, -1); }
        }
        "#,
    );
    let (_root, mut runtime) = basic_party_runtime()?;
    runtime.start_authored(program, "test::main", &[])?;
    let error = format!("{:#}", runtime.step().unwrap_err());
    assert!(error.contains("invalid target level"), "{error}");
    let party = runtime.world.party.unwrap();
    assert_eq!(party.member(&source::character(1)).unwrap().level, 2);
    assert_eq!(party.member(&source::character(2)).unwrap().level, 1);
    Ok(())
}

#[test]
fn replacing_the_last_member_requires_another_leader() -> anyhow::Result<()> {
    let program = compile(
        r#"
        use game::party;
        use game::story;
        asset Other: game::characters::Character = "characters/test-2";
        pub task main() {
            let hero = party::leader();
            if !party::can_lead(hero) || party::remove_member(hero) || party::leader() != hero { return; }
            if !party::add_member(Other) || !party::remove_member(hero) { return; }
            if party::can_lead(hero) || party::set_leader(hero) { return; }
            story::set_flag(1, party::leader() == Other && !party::remove_member(Other));
        }
    "#,
    );
    let (_root, mut runtime) = basic_party_runtime()?;
    runtime.start_authored(program, "test::main", &[])?;
    runtime.step()?;
    assert!(runtime.world.event_flags.contains(&1));
    assert_eq!(
        runtime.world.party.unwrap().formation,
        [source::character(2)]
    );
    Ok(())
}

#[test]
fn authored_inventory_handles_empty_slots_and_unbound_rewards() -> anyhow::Result<()> {
    let program = compile(
        r#"
        use game::party;
        use game::story;
        use game::party::EquipmentSlot;
        use game::party::EquippedItem;
        asset Hero: game::characters::Character = "characters/test-1";
        asset Sword: game::items::Item = "items/test-001";
        asset Slash: game::artes::Arte = "battle/artes/test-001";
        asset Knight: game::titles::Title = "titles/knight";
        asset Soup: game::recipes::Recipe = "cooking/recipes/soup";
        pub task main() {
            if !party::unequip_item(Hero, EquipmentSlot::Weapon) { return; }
            if party::unequip_item(Hero, EquipmentSlot::Weapon) { return; }
            match party::equipped_item(Hero, EquipmentSlot::Weapon) {
                EquippedItem::Empty => { story::set_flag(1, true); },
                EquippedItem::Item(_) => { return; },
            }
            if party::take_item(Sword, 2) || party::item_count(Sword) != 1 { return; }
            if !party::equip_item(Hero, Sword) { return; }
            match party::equipped_item(Hero, EquipmentSlot::Weapon) {
                EquippedItem::Empty => { return; },
                EquippedItem::Item(item) => { story::set_flag(2, item == Sword); },
            }
            let initial = party::equipped_title(Hero);
            party::learn_title(Knight);
            let previous = party::equip_title(Knight);
            story::set_flag(3, previous == initial && party::has_title(Knight)
                && party::equipped_title(Hero) == Knight);
            party::forget_arte(Hero, Slash);
            if party::has_arte(Hero, Slash) { return; }
            party::learn_arte(Hero, Slash);
            story::set_flag(4, party::has_arte(Hero, Slash));
            party::learn_recipe(Soup);
            let rank = party::raise_recipe_proficiency(Hero, Soup, 2);
            story::set_flag(5, party::has_recipe(Soup) && rank == 2
                && party::recipe_proficiency(Hero, Soup) == rank);
            if party::spend_gald(11) || party::gald() != 10 { return; }
            story::set_flag(6, party::spend_gald(10) && party::gald() == 0);
        }
    "#,
    );
    let (_root, library) = source::library_with(|root| {
        source::write(
            root,
            "titles/knight/title.jsonc",
            &serde_json::json!({"character":source::character(1),"text":{"name":"Knight","description":""}}),
        )?;
        source::write(
            root,
            "cooking/recipes/soup/recipe.jsonc",
            &serde_json::json!({
                "order":1, "text":{"name":"Soup","description":""},
                "effects":["hp_recovery"], "required":[source::item(3)],
                "cooks":{"characters/test-1":{"stars":2,"recovery":[5,10,15]}}
            }),
        )
    })?;
    let data = SessionData::load(source::files(&library)?.as_ref())?;
    let mut runtime = party_runtime(library, data)?;
    runtime.world.party.as_mut().unwrap().gald = 10;
    runtime.start_authored(program, "test::main", &[])?;
    runtime.step()?;
    assert_eq!(runtime.world.event_flags, (1..=6).collect());
    assert_eq!(runtime.world.party.as_ref().unwrap().spent_gald, 10);
    Ok(())
}

#[test]
fn authored_equipment_refuses_swaps_without_spending_stock() -> anyhow::Result<()> {
    let program = compile(
        r#"
        use game::party;
        use game::story;
        use game::party::EquipmentSlot;
        asset Hero: game::characters::Character = "characters/test-1";
        asset Other: game::characters::Character = "characters/test-2";
        asset Sword: game::items::Item = "items/test-001";
        asset Blade: game::items::Item = "items/blade";
        asset Gel: game::items::Item = "items/gel";
        pub task main() {
            story::set_flag(1, !party::equip_item(Hero, Blade));
            story::set_flag(2, party::item_stack_limit(Gel) == 5 && party::give_item(Gel, 4)
                && !party::give_item(Gel, 2) && !party::equip_item(Hero, Gel));
            story::set_flag(3, party::give_item(Blade, 1) && !party::equip_item(Other, Blade));
            let limit = party::item_stack_limit(Sword);
            story::set_flag(4, party::give_item(Sword, limit) && !party::equip_item(Hero, Sword));
            story::set_flag(5, !party::unequip_item(Hero, EquipmentSlot::Weapon));
            story::set_flag(6, !party::equip_item(Hero, Blade));
            story::set_flag(7, party::item_count(Sword) == limit && party::item_count(Blade) == 1);
            story::set_flag(8, party::take_item(Sword, 1) && party::equip_item(Hero, Blade));
            story::set_flag(9, party::item_count(Sword) == limit && party::item_count(Blade) == 0
                && party::item_count(Gel) == 4);
        }
        "#,
    );
    let (_root, library) = source::library_with(|root| {
        source::write(
            root,
            "items/blade/item.jsonc",
            &serde_json::json!({
                "category":"dual_blades", "characters":[source::character(1)],
                "text":{"name":"Blade","description":"","details":""}
            }),
        )?;
        source::write(
            root,
            "items/gel/item.jsonc",
            &serde_json::json!({
                "category":"gel", "characters":"all", "stack_limit":5,
                "text":{"name":"Gel","description":"","details":""}
            }),
        )
    })?;
    let data = SessionData::load(source::files(&library)?.as_ref())?;
    let mut runtime = party_runtime(library, data)?;
    runtime.start_authored(program, "test::main", &[])?;
    runtime.step()?;
    assert_eq!(runtime.world.event_flags, (1..=9).collect());
    Ok(())
}

#[test]
fn authored_equipment_round_trips_the_narikiri_slot() -> anyhow::Result<()> {
    let program = compile(
        r#"
        use game::party;
        use game::story;
        use game::party::EquipmentSlot;
        use game::party::EquippedItem;
        asset Hero: game::characters::Character = "characters/test-1";
        asset Doll: game::items::Item = "items/test-004";
        pub task main() {
            if !party::equip_item(Hero, Doll) { return; }
            match party::equipped_item(Hero, EquipmentSlot::Narikiri) {
                EquippedItem::Item(item) => { if item != Doll { return; } },
                EquippedItem::Empty => { return; },
            }
            if !party::unequip_item(Hero, EquipmentSlot::Narikiri) { return; }
            match party::equipped_item(Hero, EquipmentSlot::Narikiri) {
                EquippedItem::Item(_) => { return; },
                EquippedItem::Empty => { story::set_flag(1, party::item_count(Doll) == 1); },
            }
        }
        "#,
    );
    let (_root, library) = source::library_with(|_| Ok(()))?;
    let mut data = SessionData::load(source::files(&library)?.as_ref())?;
    let doll = source::item(4);
    let definition = data.items.get_mut(&doll).unwrap();
    definition.equipment_kind = Some(resonance_content::session::NARIKIRI_KIND);
    definition.stack_limit = 1;
    let menu = Arc::make_mut(data.rules.as_mut().unwrap());
    let skills = ["ex-skills/test"; 4];
    let levels = [skills; 4];
    menu.items[&doll].properties.battle_form = Some(serde_json::from_value(serde_json::json!({
        "model":"battle/party/test", "profile":"battle/profiles/test",
        "artes":[source::arte(1)], "guard":source::arte(1), "normal_combo_limit":3,
        "shortcuts":[null,null,null,null],
        "ex_skills":{"name":"Test","initial":skills,"board":{"levels":levels,"compounds":{}}}
    }))?);
    data.initial.items.insert(doll.clone(), 1);
    let mut runtime = party_runtime(library, data)?;
    runtime.start_authored(program, "test::main", &[])?;
    runtime.step()?;
    assert!(runtime.world.event_flags.contains(&1));
    let party = runtime.world.party.as_ref().unwrap();
    assert!(party.stored_dolls.contains_key(&doll));
    Ok(())
}

#[test]
fn actor_motion_uses_the_live_handle_and_field_tick_clock() {
    let program = compile(
        r#"
        use game::actors;
        use game::actors::Pace;
        use game::actors::Emote;
        use game::field;
        pub task main() {
            let actor = actors::controlled();
            actors::set(actor, actors::Property::TintRed, 201);
            actors::set_position(actor, 10, 4, 0);
            actors::move_to(actor, 12, 4, 40, Pace::Duration(4ticks));
            actors::automatic_animation(actor, 0ticks);
            while actors::is_moving(actor) {
                await field::next_update();
            }
            actors::move_to(actor, 13, 5, 0, Pace::Speed(1));
            while actors::is_moving(actor) {
                await field::next_update();
            }
            actors::face(actor, -90);
            // The flash clears under automatic lighting. The script property remains readable.
            if actors::heading(actor) == 270 && actors::get(actor, actors::Property::TintRed) == 201 {
                actors::emote(actor, Emote::Question, 12ticks);
            }
        }
        "#,
    );
    let mut runtime = runtime_with(ResourceLibrary {
        halve_actor_tint_writes: true,
        ..Default::default()
    });
    runtime.world.controlled_actor = 71;
    runtime
        .world
        .insert_actor(71, resonance_events::Actor::new(1, [0.; 3]));
    runtime.start_authored(program, "test::main", &[]).unwrap();
    // Grounded movement ignores destination Z and still covers the last half unit.
    for x in [10., 10.5, 11., 11.5, 12.] {
        runtime.step().unwrap();
        assert_eq!(runtime.world.actors[&71].position, [x, 4., 0.]);
        assert!(runtime.world.emotes.is_empty());
    }
    // A diagonal speed step leaves a fraction of a unit on both axes.
    runtime.step().unwrap();
    assert!((12.7..12.71).contains(&runtime.world.actors[&71].position[0]));
    runtime.step().unwrap();
    assert_eq!(runtime.world.actors[&71].position, [13., 5., 0.]);
    let emote = &runtime.world.emotes[&0];
    assert_eq!((emote.actor, emote.duration), (71, Some(12)));
    assert_eq!(emote.kind, resonance_events::emote::Kind::Question);
}

#[test]
fn timed_motion_finishes_even_when_one_step_rounds_to_zero() {
    let program = compile(
        r#"
        use game::actors;
        use game::field;
        pub task main() {
            let actor = actors::controlled();
            actors::move_to(actor, 8193, 0, 0, actors::Pace::Duration(2048ticks));
            while actors::is_moving(actor) { await field::next_update(); }
        }
        "#,
    );
    let mut runtime = runtime();
    runtime.world.controlled_actor = 1;
    runtime
        .world
        .insert_actor(1, resonance_events::Actor::new(1, [8192., 0., 0.]));
    runtime.start_authored(program, "test::main", &[]).unwrap();
    runtime.step().unwrap();
    for _ in 0..2048 {
        assert!(runtime.world.actors[&1].motion.is_some());
        runtime.step().unwrap();
    }
    assert_eq!(runtime.world.actors[&1].position[0], 8193.);
    assert!(runtime.world.actors[&1].motion.is_none());
}

#[test]
fn field_choice_returns_the_selected_line_or_zero_after_the_window_closes() {
    use resonance_events::dialogue::{ChoiceExit, TextToken};

    let program = compile(
        r#"
        use game::field;
        use game::story;
        message fare(cost: i32) = "Pay {cost} gald?\nYes\nNo";
        pub task main() {
            let line = await field::choose(fare(50), 2, 3);
            story::set_flag(40 + line, true);
        }
    "#,
    );
    for (reason, flag) in [(ChoiceExit::Confirm, 43), (ChoiceExit::Cancel, 40)] {
        let mut runtime = runtime();
        runtime
            .start_authored(program.clone(), "test::main", &[])
            .unwrap();
        runtime.step().unwrap();
        assert!(matches!(
            &runtime.world.dialogue[&0].body.tokens[..],
            [TextToken::Text { text }] if text == "Pay 50 gald?\nYes\nNo"
        ));
        let choice = runtime.world.choices.get_mut(&0).unwrap();
        let lines = choice.selection.lines_mut().unwrap();
        assert_eq!(
            (lines.first_line, lines.last_line, lines.selected_line),
            (1, 2, 1)
        );
        lines.selected_line = 2;
        choice.finish(reason).unwrap();
        runtime.step().unwrap();
        assert!(!runtime.player_has_control());
        assert!(!runtime.world.event_flags.contains(&flag));
        runtime.world.dialogue[&0].operation.complete(None).unwrap();
        runtime.step().unwrap();
        assert!(runtime.world.event_flags.contains(&flag));
        assert!(runtime.world.choices.is_empty());
        assert!(runtime.world.dialogue.is_empty());
        assert!(runtime.player_has_control());
    }
}

#[test]
fn field_choice_rejects_invalid_input_before_opening_a_window() {
    for (body, first, last, error) in [
        (r"Yes\nNo", 0, 1, "invalid choice line range"),
        (r"Yes\nNo", 2, 1, "invalid choice line range"),
        (r"Yes\nNo", 1, 3, "invalid choice line range"),
        ("Prompt\u{c}Yes\\nNo", 1, 2, "choices require a single page"),
    ] {
        let program = compile(&format!(
            r#"use game::field; pub task main() {{ let line = await field::choose("{body}", {first}, {last}); }}"#
        ));
        let mut runtime = runtime();
        runtime.start_authored(program, "test::main", &[]).unwrap();
        assert!(format!("{:#}", runtime.step().unwrap_err()).contains(error));
        assert!(runtime.world.choices.is_empty());
        assert!(runtime.world.dialogue.is_empty());
    }
}

fn scene_runtime() -> anyhow::Result<(tempfile::TempDir, EventRuntime)> {
    let (root, library) = source::library_with(|root| {
        use serde_json::json;
        source::write(
            root,
            "skits/test/skit.jsonc",
            &json!({"script":"skits/test/scenario.sym","replay_order":7}),
        )?;
        source::write(
            root,
            "battle/formations/test/formation.jsonc",
            &json!({"actors":[]}),
        )?;
        source::write(
            root,
            "battle/arenas/test/arena.jsonc",
            &json!({"light_position":[0,1,0],"layers":[{"name":"fixture","model":{"mesh":"fixture/arena.glb"}}]}),
        )
    })?;
    let data = SessionData::load(source::files(&library)?.as_ref())?;
    Ok((root, party_runtime(library, data)?))
}

#[test]
fn sibling_tasks_cannot_start_a_skit_and_battle_in_the_same_update() -> anyhow::Result<()> {
    let program = compile(
        r#"
        use game::battle;
        use game::skits;
        asset Scene: skits::Skit = "skits/test";
        asset Foes: battle::Formation = "battle/formations/test";
        asset Arena: battle::Arena = "battle/arenas/test";
        task run(battle: bool) {
            if battle {
                let result = await battle::start(Foes, Arena, battle::DefeatPolicy::ResumeEvent);
            } else {
                await skits::play(Scene, false);
            }
        }
        pub task main(battle_first: bool) {
            let child = spawn run(!battle_first);
            await run(battle_first);
            await child;
        }
    "#,
    );
    let (_root, mut runtime) = scene_runtime()?;
    for battle_first in [true, false] {
        let handle = runtime.start_authored(
            program.clone(),
            "test::main",
            &[i32::from(battle_first).into()],
        )?;
        for battle in [battle_first, !battle_first] {
            runtime.step()?;
            let world = &mut runtime.world;
            match (world.battle_request.take(), world.skit_request.take()) {
                (Some(r), None) if battle => r.complete(resonance_events::battle::Outcome::Victory),
                (None, Some(r)) if !battle => r.operation.complete(None),
                _ => panic!("expected exactly one scene request, battle={battle}"),
            }
            .map_err(anyhow::Error::msg)?;
        }
        runtime.cancel_authored(handle)?;
    }
    Ok(())
}

#[test]
fn authored_timers_and_skit_replays_use_session_state() -> anyhow::Result<()> {
    let program = compile(
        r#"
        use game::clock;
        use game::field;
        use game::skits;
        use game::story;
        asset Scene: skits::Skit = "skits/test";
        pub task main() {
            clock::reset_field_ticks();
            clock::reset_scenario_ticks();
            clock::set_ring_timer(4ticks);
            clock::set_field_countdown(2ticks);
            await field::next_update();
            story::set_flag(1, clock::scenario_ticks() == 1ticks && clock::field_ticks() == 1ticks
                && clock::ring_timer() == 3ticks && clock::field_countdown() == 1ticks);
            if !skits::set_prompts(false) || skits::set_prompts(false) { return; }
            if skits::replay_count() != 1 { return; }
            let replay = skits::replay_at(0);
            if replay != Scene || !skits::viewed(replay) { return; }
            await skits::play_once(replay, false);
            await skits::preview(replay);
            await skits::play(replay, false);
            story::set_flag(2, true);
        }
    "#,
    );
    let (_root, mut runtime) = scene_runtime()?;
    let key = document::Key::new("skits/test")?;
    runtime
        .world
        .party
        .as_mut()
        .unwrap()
        .viewed_skits
        .insert(key.clone());
    let handle = runtime.start_authored(program, "test::main", &[])?;
    runtime.step()?;
    runtime.step()?;
    assert_eq!(runtime.world.event_flags, [1].into());
    assert!(
        runtime
            .world
            .party
            .as_ref()
            .unwrap()
            .travel
            .skit_prompts_disabled
    );
    let preview = runtime.world.skit_request.take().unwrap();
    assert_eq!(preview.key, key);
    assert!(preview.preview && preview.skippable);
    preview
        .operation
        .complete(None)
        .map_err(anyhow::Error::msg)?;
    runtime.step()?;
    let replay = runtime.world.skit_request.take().unwrap();
    assert_eq!(replay.key, key);
    assert!(!replay.preview && !replay.skippable);
    runtime.cancel_authored(handle)?;
    assert_eq!(
        replay.operation.progress().outcome,
        Some(Outcome::Cancelled)
    );
    runtime.step()?;
    assert!(!runtime.world.event_flags.contains(&2));
    Ok(())
}

#[test]
fn authored_travel_applies_scene_effects_and_waits_for_the_field() -> anyhow::Result<()> {
    use resonance_events::{AudioCommand, MusicCommand, NamedAudioCommand};
    let program = compile(
        r#"
        use game::audio;
        use game::audio::MusicControl;
        use game::effects;
        use game::effects::Transition;
        use game::environment;
        use game::field;
        use game::story;
        asset Map: field::Field = "fields/test";
        asset Chime: audio::Sound = "audio/sounds/chime";
        task delayed() {
            await field::next_update();
            story::set_flag(2, true);
        }
        pub task main() {
            if field::is_current(Map) { return; }
            environment::set_texture_animation(false);
            environment::reset_texture_animation();
            audio::control_music(MusicControl::Suspend);
            audio::fade_music(64, 10ticks);
            audio::sound_with_pan(Chime, -20, 72);
            effects::transition(Transition::FadeToWhite, 12ticks);
            effects::rumble(0, 3ticks, true);
            let child = spawn delayed();
            await field::change(Map, -4, 2, 1, -90);
            await child;
            story::set_flag(1, true);
        }
    "#,
    );
    let (_root, library) = source::library_with(|root| {
        source::write(
            root,
            "audio/sounds/chime/sound.jsonc",
            &serde_json::json!({"kind":"effect","file":"audio/sounds/chime/sample.flac"}),
        )
    })?;
    let mut runtime = runtime_with(ResourceLibrary {
        library: Some(library),
        ..Default::default()
    });
    runtime.world.texture_animation_enabled = true;
    let handle = runtime.start_authored(program.clone(), "test::main", &[])?;
    runtime.step()?;
    let world = &runtime.world;
    assert!(!world.texture_animation_enabled);
    assert_eq!(world.texture_animation_tick, 0);
    assert!(matches!(
        world.audio_commands.as_slice(),
        [
            AudioCommand::Music(MusicCommand::Suspend),
            AudioCommand::MusicVolume {
                volume: 64,
                duration_ticks: 10
            },
            AudioCommand::Named(NamedAudioCommand::Sound {
                pan: 54,
                volume: 72,
                slot: None,
                ..
            }),
        ]
    ));
    assert!(world.fade.as_ref().unwrap().white);
    assert_eq!(world.rumble.unwrap().remaining(world.tick), Some(3));
    let transfer = world.field_transition.as_ref().unwrap();
    assert_eq!(transfer.map.as_str(), "fields/test");
    assert_eq!(transfer.position, [-4., 2., 1.]);
    assert_eq!(transfer.heading, 270.);
    assert!(transfer.operation.is_pending());
    let operation = transfer.operation.clone();
    runtime.step()?;
    assert!(runtime.world.event_flags.is_empty()); // The source scene is retiring.
    runtime.cancel_authored(handle)?;
    assert_eq!(operation.progress().outcome, Some(Outcome::Cancelled));
    assert!(runtime.world.field_transition.is_none());
    runtime.start_authored(program, "test::main", &[])?;
    runtime.step()?;
    let retry = runtime.world.field_transition.as_ref().unwrap();
    assert!(retry.operation.is_pending());
    assert_ne!(retry.operation.id(), operation.id());
    Ok(())
}

#[test]
fn released_field_transfer_reclaims_only_available_control_until_cancelled() -> anyhow::Result<()> {
    let program = compile(
        r#"
        use game::field;
        asset Map: field::Field = "fields/test";
        pub task main() {
            field::release_control();
            await field::next_update();
            await field::change(Map, 0, 0, 0, 0);
        }
        pub task other() { await field::wait_ticks(5ticks); }
    "#,
    );
    let (_root, library) = source::library_with(|_| Ok(()))?;
    let mut runtime = runtime_with(ResourceLibrary {
        library: Some(library),
        ..Default::default()
    });
    let handle = runtime.start_authored(program.clone(), "test::main", &[])?;
    runtime.step()?;
    assert!(runtime.player_has_control());
    runtime.step()?;
    assert!(!runtime.player_has_control());
    let operation = runtime
        .world
        .field_transition
        .as_ref()
        .unwrap()
        .operation
        .clone();
    runtime.cancel_authored(handle)?;
    assert_eq!(operation.progress().outcome, Some(Outcome::Cancelled));
    assert!(runtime.world.field_transition.is_none());
    assert!(runtime.player_has_control());

    runtime.start_authored(program.clone(), "test::main", &[])?;
    runtime.step()?;
    let other = runtime.start_authored(program, "test::other", &[])?;
    for _ in 0..8 {
        runtime.step()?;
        if !runtime.is_active(other) {
            break;
        }
        assert!(!runtime.world.input_enabled);
        assert!(runtime.world.field_transition.is_none());
    }
    assert!(!runtime.is_active(other));
    let operation = runtime
        .world
        .field_transition
        .as_ref()
        .unwrap()
        .operation
        .clone();
    assert!(!runtime.player_has_control());
    runtime.step()?;
    assert_eq!(
        runtime
            .world
            .field_transition
            .as_ref()
            .unwrap()
            .operation
            .id(),
        operation.id()
    );
    Ok(())
}

#[test]
fn stock_menu_returns_to_the_field_and_releases_cancelled_requests() -> anyhow::Result<()> {
    let program = compile(
        r#"
        use game::story;
        use game::ui;
        pub task nested() {
            let child = spawn main();
            await child;
        }
        pub task main() {
            await ui::main_menu();
            story::set_synopsis(25, 2, 0);
            story::set_flag(41, story::synopsis(25) == 2);
        }
    "#,
    );
    let (_root, mut runtime) = basic_party_runtime()?;
    let handle = runtime.start_authored(program.clone(), "test::main", &[])?;
    runtime.step()?;
    assert!(runtime.world.menu_request.is_some());
    runtime.cancel_authored(handle)?;
    assert!(runtime.world.menu_request.is_none());

    // A screen can fail to open, or close after cancelling its own operation.
    for already_cancelled in [false, true] {
        let handle = runtime.start_authored(program.clone(), "test::nested", &[])?;
        runtime.step()?;
        let menu = runtime.world.menu_request.take().unwrap();
        if already_cancelled {
            menu.operation.cancel();
        }
        runtime.cancel_screen(&menu.operation);
        assert_eq!(menu.operation.progress().outcome, Some(Outcome::Cancelled));
        assert!(!runtime.is_active(handle));
        assert!(runtime.player_has_control());
        runtime.step()?;
        assert!(!runtime.world.event_flags.contains(&41));
    }

    runtime.start_authored(program, "test::main", &[])?;
    runtime.step()?;
    assert!(!runtime.world.event_flags.contains(&41));
    let menu = runtime.world.menu_request.take().unwrap();
    assert!(matches!(menu.target, resonance_events::menu::Target::Main));
    menu.operation
        .complete(Some(0))
        .map_err(anyhow::Error::msg)?;
    runtime.step()?;
    assert!(runtime.world.event_flags.contains(&41));
    Ok(())
}
