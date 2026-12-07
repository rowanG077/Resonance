use crate::scene::{self, Timeline, checkpoints, fixture, menu_fixture as source, scene, scenes};
use resonance_content::{library::Library, session::SessionData, skit::document};
use resonance_events::dialogue::{ChoiceExit, TextToken};
use resonance_events::{EventRuntime, Outcome, ResourceLibrary};
use serde_json::json;
use std::sync::Arc;
use symphonia_script::Program;

fn run_first_update(runtime: &mut EventRuntime, program: Arc<Program>) -> anyhow::Result<i32> {
    let handle = runtime.start_authored(program, "test::main", &[])?;
    runtime.step()?;
    Ok(handle)
}

fn runtime() -> EventRuntime {
    runtime_with(ResourceLibrary::default())
}

fn linked_runtime(library: Library) -> EventRuntime {
    runtime_with(ResourceLibrary {
        library: Some(library),
        ..Default::default()
    })
}

fn runtime_with(resources: ResourceLibrary) -> EventRuntime {
    // A legacy event remains suspended while authored foreground work uses another slot.
    scene! {
        state: input_enabled = true;
        using resources;
        main: YieldCommand(0, 5);
        registry: &[];
    }
}

#[track_caller]
fn start_main(program: Arc<Program>) -> EventRuntime {
    let mut runtime = runtime();
    runtime.start_authored(program, "test::main", &[]).unwrap();
    runtime
}

fn control_actor(runtime: &mut EventRuntime, id: i32, position: [f32; 3]) {
    runtime.world.controlled_actor = id;
    runtime
        .world
        .insert_actor(id, resonance_events::Actor::new(1, position));
}

fn actor_script(id: i32, position: [f32; 3], program: Arc<Program>) -> EventRuntime {
    let mut scene = runtime();
    control_actor(&mut scene, id, position);
    scene.start_authored(program, "test::main", &[]).unwrap();
    scene
}

#[track_caller]
fn fault(runtime: &mut EventRuntime, expected: &str) {
    let error = runtime.step().unwrap_err();
    assert!(
        format!("{error:#}").contains(expected),
        "expected {expected}: {error:#}"
    );
}

#[test]
fn typed_templates_expand_in_rust_and_wait_for_their_notice() {
    let program = field_script! { field, text, story, characters::Character, items::Item; r#"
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
    "# };
    let (_root, library) = fixture::package(json!({})).unwrap();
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
    run_first_update(&mut runtime, program).unwrap();
    let notice = runtime.dialogue();
    let text = notice
        .body
        .tokens
        .iter()
        .map(|token| match token {
            TextToken::Text { text } => text.as_str(),
            _ => panic!("template should resolve to ordinary literal dialogue"),
        })
        .collect::<String>();
    assert_eq!(text, "Lloyd found -2 Apple Gels.");
    assert!(!runtime.player_has_control());
    assert!(!runtime.flag(42));
    notice.operation.complete(None).unwrap();
    assert!(runtime.after(2).flag(42));
    assert!(runtime.player_has_control());

    let error =
        crate::compile_field("use game::text; pub task main() { let item = text::item(-1); }")
            .unwrap_err();
    assert!(error.contains("game::items::Item"), "{error}");
}

scenes! {
    compiled_field_branch_and_wait_share_the_existing_event_dispatcher(e) {
        setup { let program = field_script! { field, story; r#"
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
        "# }; }
        start start_main(program.clone());
        after(1): e.flags() => [41, 43], e.active_instances() => 2;
        after(1): !e.flag(u16::MAX);
        after(1): e.flag(u16::MAX), e.player_has_control(), !e.main_finished();
        run: e.start_authored(program, "test::main", &[]).unwrap();
        after(1): e.player_has_control();
        after(1): e.main_finished(), e.active_instances() => 0;
    }
}

#[test]
fn authored_portraits_combine_imported_speech_named_blinks_and_manual_layers() -> anyhow::Result<()>
{
    use resonance_content::skit::document::portraits;

    let key = portraits::Key::new("portraits/test/idle")?;
    let (_root, library) = fixture::package(json!({
        (key.entry_path()): {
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
        },
        (portraits::PATH): {"851968":key},
        (portraits::TRACKS): {"0":{
            "tracks":[
                [{"image":1,"position":[0,0],"ticks":0}],
                [{"image":2,"position":[8,0],"ticks":0},{"image":1,"position":[8,0],"ticks":0}],
                []
            ],
            "repeat":[true,true,false]
        }}
    }))?;
    let mut catalog = document::capture(&mut library.snapshot(), &|| false)?;
    catalog
        .portrait_scales
        .insert(catalog.portrait_handle(&key)?, [1; 2]);
    let mut runtime = runtime_with(ResourceLibrary {
        library: Some(library),
        skits: Some(Arc::new(catalog)),
        ..Default::default()
    });
    runtime.world.skit = Some(Default::default());
    let program = field_script! { field, portraits; r#"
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
    "# };
    run_first_update(&mut runtime, program)?;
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

scenes! {
    authored_story_flags_reject_ids_outside_save_storage(e; id in [-1, 65536]) {
        start start_main(field_script! { story; main format!("story::set_flag({id}, true);") });
        run: fault(e, "invalid story flag ID");
    }

    authored_utf8_notice_uses_real_dialogue_and_cancels_late_completion(e) {
        start runtime();
        let handle = run_first_update(e, field_script! { field, story; r#"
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
        "# }).unwrap();
        let notice = e.dialogue();
        let operation = notice.operation.clone();
        now: matches!(&notice.body.tokens[0], TextToken::Text { text } if text == "Café — コレット");
        run: e.cancel_authored(handle).unwrap();
        now: operation.progress().outcome => Some(Outcome::Cancelled),
            operation.complete(None).is_err(), e.world.dialogue.is_empty(), e.player_has_control();
        after(1): !e.flag(42), !e.flag(43), !e.main_finished();
    }

    dialogue_completion_resumes_the_authored_caller_without_an_extra_service_wait(e) {
        start start_main(field_script! { field, story; main r#"
            await field::notice("Ready.");
            story::set_flag(42, true);
        "# });
        after(1);
        run: e.dialogue().operation.complete(None).unwrap();
        after(1): e.flag(42), e.player_has_control();
    }

    concurrent_children_join_fixed_results_in_the_existing_stable_slot_order(e) {
        start start_main(field_script! { field, story; r#"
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
        "# });
        after(1): e.active_instances() => 4, !e.flag(42);
        after(1): e.active_instances() => 3, !e.flag(42);
        after(1): e.active_instances() => 2, !e.flag(42);
        after(1): e.flag(42), e.player_has_control(), e.active_instances() => 1;
    }

    parent_completion_cancels_queued_and_running_unjoined_children(e) {
        setup { let program = field_script! { field, story; r#"
            pub task main() { spawn prompt(); }
            pub task delayed() { spawn prompt(); await field::next_update(); }
            task prompt() {
                story::set_flag(41, true);
                await field::notice("Waiting.");
                story::set_flag(42, true);
            }
        "# }; }
        start start_main(program.clone());
        after(1): !e.flag(41), e.player_has_control();
        run: e.start_authored(program, "test::delayed", &[]).unwrap();
        after(1): e.flag(41);
        let operation = e.dialogue().operation.clone();
        after(1): operation.progress().outcome => Some(Outcome::Cancelled), !e.flag(42),
            e.world.dialogue.is_empty(), e.player_has_control(), e.active_instances() => 1;
    }
}

#[test]
fn a_child_fault_retires_its_parent_and_sibling_operations() -> anyhow::Result<()> {
    let program = field_script! { field, story; r#"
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
    "# };
    let (_root, library) = fixture::package(json!({}))?;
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
        control_actor(&mut runtime, 1, [0.; 3]);
        runtime.start_authored(program.clone(), "test::main", &[travel.into()])?;
        runtime.after(1);
        let operation = runtime.dialogue().operation.clone();
        fault(&mut runtime, expected);
        checkpoints! { runtime;
            now: operation.progress().outcome => Some(Outcome::Cancelled),
                operation.complete(None).is_err(), runtime.world.dialogue.is_empty(),
                !runtime.flag(42), runtime.active_instances() => 1;
        }
    }
    Ok(())
}

scenes! {
    joining_consumes_the_child_handle(e) {
        start start_main(field_script! { ; r#"
            pub task main() {
                let child = spawn done();
                await child;
                await child;
            }
            task done() {}
        "# });
        after(1);
        run: fault(e, "already joined");
        now: e.active_instances() => 1;
    }
}

#[test]
fn authored_state_survives_field_retirement_without_retaining_a_vm() {
    let script =
        crate::compile_field("state visits: i32 = 0; pub task main() { visits += 1; }").unwrap();
    let visit = |runtime: &mut EventRuntime| {
        run_first_update(runtime, script.clone()).unwrap();
        runtime.world.script_state["test::visits"]
            .as_scalar()
            .unwrap()
    };
    let mut first = runtime();
    assert_eq!(visit(&mut first), 1);

    let (mut world, memory) = first.persistent_state().unwrap().into_world();
    world.input_enabled = true;
    let legacy = scene::program(&[0x20ff], &[], None);
    let mut second =
        EventRuntime::with_state(legacy, Arc::new(ResourceLibrary::default()), world, memory)
            .unwrap();
    assert_eq!(visit(&mut second), 2);
}

scenes! {
    suspended_actor_handles_cannot_interact_with_a_replacement(e) {
        start actor_script(1, [0.; 3], field_script! { actors, field; main r#"
            let actor = actors::controlled();
            await field::wait_ticks(1ticks);
            await actors::interact(actor);
        "# });
        after(1);
        run: e.world.insert_actor(1, resonance_events::Actor::new(1, [10.; 3])),
            fault(e, "actor handle is stale");
        now: e.actor(1).visible;
    }
}

#[test]
fn memory_circle_unlock_requires_confirmation_and_cancellation_releases_both_windows() {
    let program = crate::bundled_field("field::memory");
    let text = |text: &str| {
        resonance_content::font::SystemText(vec![resonance_content::font::TextSpan::Text {
            text: text.into(),
            color: 0,
        }])
    };
    let gem = resonance_content::items::Key::new("items/memory-gem").unwrap();
    let (_root, library) = fixture::package(json!({
        (gem.entry_path()): {"category":"article","characters":"all","stack_limit":20}
    }))
    .unwrap();
    let data = fixture::session(&library).unwrap();
    let party = resonance_events::party::Party::new(&data, Default::default()).unwrap();
    let mut runtime = runtime_with(ResourceLibrary {
        library: Some(library),
        session_data: Some(Arc::new(data)),
        memory_circle_text: resonance_content::field::settings::SavePointText {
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
    let unlock = |runtime: &mut EventRuntime| {
        let handle = runtime
            .start_authored(program.clone(), "field::memory::unlock", &[0.into()])
            .unwrap();
        runtime.after(1);
        handle
    };
    let task = unlock(&mut runtime);
    runtime.cancel_authored(task).unwrap();
    checkpoints! { runtime;
        now: runtime.world.dialogue.is_empty(), runtime.world.choices.is_empty(),
            runtime.player_has_control(), !runtime.flag(851);
    }

    use resonance_events::dialogue::ChoiceExit::{Cancel, Confirm, Timeout};
    // Choice stores zero-based message lines: Yes is line 1, No is line 2.
    for (reason, line, gems, unlocked) in [
        (Cancel, 1, 1, false),
        (Confirm, 2, 1, false),
        (Timeout, 1, 1, false),
        (Confirm, 1, 0, false),
        (Confirm, 1, 1, true),
    ] {
        let party = runtime.world.party.as_mut().unwrap();
        party.items.insert(gem.clone(), gems);
        unlock(&mut runtime);
        let choice = runtime.world.choices.get_mut(&0).unwrap();
        choice.selection.lines_mut().unwrap().selected_line = line;
        choice.finish(reason).unwrap();
        runtime.dialogue().operation.complete(None).unwrap();
        runtime.after(1);
        if gems == 0 {
            assert!(!runtime.player_has_control());
            runtime.dialogue().operation.complete(None).unwrap();
            runtime.after(1);
        }
        checkpoints! { runtime;
            now: runtime.player_has_control(), runtime.flag(851) => unlocked,
                runtime.party().items.get(&gem).copied().unwrap_or(0) => gems - u8::from(unlocked);
        }
    }
}

fn party_with(files: serde_json::Value) -> anyhow::Result<(tempfile::TempDir, EventRuntime)> {
    let (root, library) = fixture::package(files)?;
    let data = fixture::session(&library)?;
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
        session_data: Some(Arc::new(data)),
        ..Default::default()
    });
    runtime.world.party = Some(party);
    Ok(runtime)
}

#[test]
fn authored_camera_follows_an_actor_and_waits_for_the_view_to_settle() {
    let program = field_script! { actors, field, camera, story; main r#"
        camera::set_target_actor(actors::controlled());
        await camera::wait();
        camera::set_target_offset(0, 6, 9);
        camera::set_orbit(320, 15, 700);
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
        camera::set_orbit(320, 15, 710);
        await field::wait_ticks(4ticks);
        let midway = camera::measure(camera::Measurement::Distance);
        story::set_flag(46, midway > 700 && midway < 710);
        await camera::wait();
        story::set_flag(45, true);
    "# };
    let mut runtime = runtime();
    // A scenario can leave a path active and a camera staged for the next field.
    let rig = runtime.world.field_camera.get_or_insert_default();
    rig.start_path();
    let mut entry = resonance_events::camera::FieldCamera::following(12);
    entry.fov_degrees = 40.;
    rig.entry = Some(entry);
    control_actor(&mut runtime, 37, [4., -5., 20.]);
    runtime.start_authored(program, "test::main", &[]).unwrap();
    checkpoints! { runtime;
        // The target command alone takes control, before the orbit is set.
        after(2): runtime.camera().target[0] => 4.;
        after(2);
        let rig = runtime.camera();
        let camera = rig.current();
        let staged = rig.entry.as_ref().unwrap();
        now: staged.actor => 12, staged.fov_degrees => 40., camera.fov_degrees => 32.5,
            camera.actor => 37, camera.offset => [0., 6., 9.],
            camera.position_bounds[0][0] => -450.,
            camera.fog.as_ref().unwrap().color => [12, 34, 56], !runtime.flag(43);
        after(1): !runtime.flag(43);
        after(1): runtime.camera().settled(), !runtime.flag(43);
        after(1): runtime.flag(43);
        // Increasing the target's lower bound eases from 4 toward 84 at rate 8.
        after(1): runtime.camera().target[0] => 14., !runtime.flag(44);
    }
    let mut at_resume = |flag| {
        runtime.until(80, |scene| scene.flag(flag));
        assert!(runtime.flag(flag), "camera never resumed at flag {flag}");
        let rig = runtime.camera();
        (rig.target[0], rig.distance)
    };
    assert_eq!(at_resume(44).0, 84.);
    // The radius changes by less than one unit per update from the very start.
    assert!(at_resume(45).1 > 709.);
    assert!(runtime.flag(46));
}

// Each inventory transaction runs against its own admitted party, using
// the same game library and one scheduler update for the whole transaction.
scenes! {
    typed_levels_do_not_interpret_negative_targets_as_party_averages(e) {
        setup { let (_root, mut scene) = party_with(json!({}))?; }
        start scene;
        run: e.start_authored(field_script! { party; r#"
            asset Other: game::characters::Character = "characters/test-2";
            pub task main() {
                party::raise_level(party::leader(), 2);
                if party::add_member(Other) { party::raise_level(Other, -1); }
            }
        "# }, "test::main", &[])?,
            fault(e, "invalid target level");
        now: e.party().member(&source::character(1)).unwrap().level => 2,
            e.party().member(&source::character(2)).unwrap().level => 1;
    }

    replacing_the_last_member_requires_another_leader(e) {
        setup { let (_root, mut scene) = party_with(json!({}))?; }
        start scene;
        run: run_first_update(e, field_script! { party, story; r#"
            asset Other: game::characters::Character = "characters/test-2";
            pub task main() {
                let hero = party::leader();
                if !party::can_lead(hero) || party::remove_member(hero) || party::leader() != hero { return; }
                if !party::add_member(Other) || !party::remove_member(hero) { return; }
                if party::can_lead(hero) || party::set_leader(hero) { return; }
                story::set_flag(1, party::leader() == Other && !party::remove_member(Other));
            }
        "# })?;
        now: e.flag(1), e.party().formation => [source::character(2)];
    }

    authored_inventory_handles_empty_slots_and_unbound_rewards(e) {
        setup {
            let (_root, mut scene) = party_with(json!({
                "titles/knight/title.jsonc": {
                    "character":source::character(1), "text":{"name":"Knight","description":""}
                },
                "cooking/recipes/soup/recipe.jsonc": {
                    "order":1, "text":{"name":"Soup","description":""},
                    "effects":["hp_recovery"], "required":[source::item(3)],
                    "cooks":{"characters/test-1":{"stars":2,"recovery":[5,10,15]}}
                }
            }))?;
        }
        start scene;
        run: e.world.party.as_mut().unwrap().gald = 10;
        run: run_first_update(e, field_script! { party, story, party::EquipmentSlot, party::EquippedItem;
            r#"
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
        "# })?;
        now: e.world.event_flags => (1..=6).collect(), e.party().spent_gald => 10;
    }

    authored_equipment_refuses_swaps_without_spending_stock(e) {
        setup {
            let (_root, mut scene) = party_with(json!({
                "items/blade/item.jsonc": {
                    "category":"dual_blades", "characters":[source::character(1)],
                    "text":{"name":"Blade","description":"","details":""}
                },
                "items/gel/item.jsonc": {
                    "category":"gel", "characters":"all", "stack_limit":5,
                    "text":{"name":"Gel","description":"","details":""}
                }
            }))?;
        }
        start scene;
        run: run_first_update(e, field_script! { party, story, party::EquipmentSlot; r#"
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
        "# })?;
        now: e.world.event_flags => (1..=9).collect();
    }

    authored_equipment_round_trips_the_narikiri_slot(e) {
        setup {
            let (_root, library) = fixture::package(json!({}))?;
            let mut data = fixture::session(&library)?;
            let doll = source::item(4);
            let definition = &mut Arc::make_mut(&mut data.rules).items[&doll];
            definition.stack_limit = Some(1);
            definition.properties.battle_form = Some(source::battle_form());
            data.initial.items.insert(doll.clone(), 1);
        }
        start party_runtime(library, data)?;
        run: run_first_update(e, field_script! { party, story, party::EquipmentSlot, party::EquippedItem;
            r#"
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
        "# })?;
        now: e.flag(1), e.party().stored_dolls.contains_key(&doll);
    }
}

scenes! {
    actor_motion_uses_the_live_handle_and_field_tick_clock(e) {
        start actor_script(71, [0.; 3], field_script! { actors, actors::Pace, actors::Emote, field; main r#"
            let actor = actors::controlled();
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
            if actors::heading(actor) == 270 {
                actors::emote(actor, Emote::Question, 12ticks);
            }
        "# });
        // Grounded movement ignores destination Z and still covers the last half unit.
        run: for x in [10., 10.5, 11., 11.5, 12.] {
            assert_eq!(e.after(1).actor(71).position, [x, 4., 0.]);
            assert!(e.world.emotes.is_empty());
        };
        // A diagonal speed step leaves a fraction of a unit on both axes.
        after(1): (12.7..12.71).contains(&e.actor(71).position[0]);
        after(1): e.actor(71).position => [13., 5., 0.];
        let emote = &e.world.emotes[&0];
        now: emote.actor => 71, emote.duration => Some(12), emote.kind => resonance_events::emote::Kind::Question;
    }

    timed_motion_finishes_even_when_one_step_rounds_to_zero(e) {
        start actor_script(1, [8192., 0., 0.], field_script! { actors, field; main r#"
            let actor = actors::controlled();
            actors::move_to(actor, 8193, 0, 0, actors::Pace::Duration(2048ticks));
            while actors::is_moving(actor) { await field::next_update(); }
        "# });
        after(1): e.actor(1).motion.is_some();
        each(2047): e.actor(1).motion.is_some();
        after(1): e.actor(1).position[0] => 8193., e.actor(1).motion.is_none();
    }

    field_choice_returns_the_selected_line_or_zero_after_the_window_closes(e; (reason, flag) in [
        (ChoiceExit::Confirm, 43), (ChoiceExit::Cancel, 40)
    ]) {
        start start_main(field_script! { field, story; r#"
            message fare(cost: i32) = "Pay {cost} gald?\nYes\nNo";
            pub task main() {
                let line = await field::choose(fare(50), 2, 3);
                story::set_flag(40 + line, true);
            }
        "# });
        after(1): matches!(&e.dialogue().body.tokens[..],
            [TextToken::Text { text }] if text == "Pay 50 gald?\nYes\nNo");
        run: {
            let choice = e.world.choices.get_mut(&0).unwrap();
            let lines = choice.selection.lines_mut().unwrap();
            assert_eq!((lines.first_line, lines.last_line, lines.selected_line), (1, 2, 1));
            lines.selected_line = 2;
            choice.finish(reason).unwrap();
        };
        after(1): !e.player_has_control(), !e.flag(flag);
        run: e.dialogue().operation.complete(None).unwrap();
        after(1): e.flag(flag), e.world.choices.is_empty(),
            e.world.dialogue.is_empty(), e.player_has_control();
    }

    field_choice_rejects_invalid_input_before_opening_a_window(e; (body, first, last, error) in [
        (r"Yes\nNo", 0, 1, "invalid choice line range"),
        (r"Yes\nNo", 2, 1, "invalid choice line range"),
        (r"Yes\nNo", 1, 3, "invalid choice line range"),
        ("Prompt\u{c}Yes\\nNo", 1, 2, "choices require a single page"),
    ]) {
        start start_main(field_script! { field;
            main format!(r#"let line = await field::choose("{body}", {first}, {last});"#) });
        run: fault(e, error);
        now: e.world.choices.is_empty(), e.world.dialogue.is_empty();
    }
}

fn scene_runtime() -> anyhow::Result<(tempfile::TempDir, EventRuntime)> {
    party_with(json!({
        "skits/test/skit.jsonc": {"script":"skits/test/scenario.sym","replay_order":7},
        "battle/formations/test/formation.jsonc": {"actors":[]},
        "battle/arenas/test/arena.jsonc": {
            "light_position":[0,1,0],
            "layers":[{"name":"fixture","model":{"mesh":"fixture/arena.glb"}}]
        }
    }))
}

#[test]
fn sibling_tasks_cannot_start_a_skit_and_battle_in_the_same_update() -> anyhow::Result<()> {
    let program = field_script! { battle, skits; r#"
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
    "# };
    let (_root, mut runtime) = scene_runtime()?;
    for battle_first in [true, false] {
        let arguments = [i32::from(battle_first).into()];
        let handle = runtime.start_authored(program.clone(), "test::main", &arguments)?;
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
    let program = field_script! { clock, field, skits, story; r#"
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
    "# };
    let (_root, mut runtime) = scene_runtime()?;
    let key = document::Key::new("skits/test")?;
    let party = runtime.world.party.as_mut().unwrap();
    party.viewed_skits.insert(key.clone());
    let handle = run_first_update(&mut runtime, program)?;
    checkpoints! { runtime;
        after(1): runtime.world.event_flags => [1].into(), runtime.party().travel.skit_prompts_disabled;
    }
    // The preview bypasses skip restrictions. Only the ordinary replay
    // remains live when the caller is cancelled.
    for preview in [true, false] {
        let request = runtime.world.skit_request.take().unwrap();
        checkpoints! { runtime;
            now: request.key => key, request.preview => preview, request.skippable => preview;
        }
        if preview {
            request
                .operation
                .complete(None)
                .map_err(anyhow::Error::msg)?;
        } else {
            runtime.cancel_authored(handle)?;
            assert_eq!(
                request.operation.progress().outcome,
                Some(Outcome::Cancelled)
            );
        }
        runtime.step()?;
    }
    assert!(!runtime.flag(2));
    Ok(())
}

#[test]
fn authored_travel_applies_scene_effects_and_waits_for_the_field() -> anyhow::Result<()> {
    use resonance_events::{AudioCommand, MusicCommand, NamedAudioCommand};
    let program = field_script! { audio, audio::MusicControl, effects, effects::Transition, environment, field, story;
        r#"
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
    "# };
    let (_root, library) = fixture::package(json!({
        "audio/sounds/chime/sound.jsonc": {"kind":"effect","file":"audio/sounds/chime/sample.flac"}
    }))?;
    let mut runtime = linked_runtime(library);
    runtime.world.texture_animation_enabled = true;
    let handle = run_first_update(&mut runtime, program.clone())?;
    let world = &runtime.world;
    checkpoints! { runtime;
        now: !world.texture_animation_enabled, world.texture_animation_tick => 0,
            matches!(world.audio_commands.as_slice(), [
                AudioCommand::Music(MusicCommand::Suspend),
                AudioCommand::MusicVolume { volume: 64, duration_ticks: 10 },
                AudioCommand::Named(NamedAudioCommand::Sound {
                    pan: 54, volume: 72, slot: None, ..
                }),
            ]),
            world.fade.as_ref().unwrap().white,
            world.rumble.unwrap().remaining(world.tick) => Some(3);
    }
    checkpoints! { runtime;
        let transfer = world.field_transition.as_ref().unwrap();
        now: transfer.map.as_str() => "fields/test", transfer.position => [-4., 2., 1.],
            transfer.heading => 270., transfer.operation.is_pending();
        let operation = transfer.operation.clone();
        after(1): runtime.world.event_flags.is_empty(); // The source scene is retiring.
        run: runtime.cancel_authored(handle)?;
        now: operation.progress().outcome => Some(Outcome::Cancelled), runtime.world.field_transition.is_none();
        run: run_first_update(&mut runtime, program)?;
        let retry = runtime.world.field_transition.as_ref().unwrap();
        now: retry.operation.is_pending(), retry.operation.id() != operation.id();
    }
    Ok(())
}

#[test]
fn released_field_transfer_reclaims_only_available_control_until_cancelled() -> anyhow::Result<()> {
    let program = field_script! { field; r#"
        asset Map: field::Field = "fields/test";
        pub task main() {
            field::release_control();
            await field::next_update();
            await field::change(Map, 0, 0, 0, 0);
        }
        pub task other() { await field::wait_ticks(5ticks); }
    "# };
    let (_root, library) = fixture::package(json!({}))?;
    let mut runtime = linked_runtime(library);
    let transfer = |runtime: &EventRuntime| {
        let request = runtime.world.field_transition.as_ref().unwrap();
        request.operation.clone()
    };
    let handle = run_first_update(&mut runtime, program.clone())?;
    checkpoints! { runtime;
        now: runtime.player_has_control();
        after(1): !runtime.player_has_control();
    }
    let operation = transfer(&runtime);
    runtime.cancel_authored(handle)?;
    checkpoints! { runtime;
        now: operation.progress().outcome => Some(Outcome::Cancelled),
            runtime.world.field_transition.is_none(), runtime.player_has_control();
    }
    run_first_update(&mut runtime, program.clone())?;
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
    let operation = transfer(&runtime);
    assert!(!runtime.player_has_control());
    runtime.step()?;
    assert_eq!(transfer(&runtime).id(), operation.id());
    Ok(())
}

#[test]
fn stock_menu_returns_to_the_field_and_releases_cancelled_requests() -> anyhow::Result<()> {
    let program = field_script! { story, ui; r#"
        pub task nested() {
            let child = spawn main();
            await child;
        }
        pub task main() {
            await ui::main_menu();
            story::set_synopsis(25, 2, 0);
            story::set_flag(41, story::synopsis(25) == 2);
        }
    "# };
    let (_root, mut runtime) = party_with(json!({}))?;
    let handle = run_first_update(&mut runtime, program.clone())?;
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
        checkpoints! { runtime;
            now: menu.operation.progress().outcome => Some(Outcome::Cancelled),
                !runtime.is_active(handle), runtime.player_has_control();
            after(1): !runtime.flag(41);
        }
    }

    run_first_update(&mut runtime, program)?;
    assert!(!runtime.flag(41));
    let menu = runtime.world.menu_request.take().unwrap();
    assert!(matches!(menu.target, resonance_events::menu::Target::Main));
    menu.operation
        .complete(Some(0))
        .map_err(anyhow::Error::msg)?;
    runtime.step()?;
    assert!(runtime.flag(41));
    Ok(())
}
