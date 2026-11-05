mod common;
#[path = "../../game/tests/common/menu_fixture.rs"]
mod menu_source;
#[path = "common/scene.rs"]
pub mod scene;

use resonance_content::{characters, library::Library, session::SessionData};
use resonance_events::*;
use scene::{
    Scene,
    bytecode::{self, arg, native, script},
    checkpoints, commands,
    formation::native_formation,
    save_result,
};
use std::sync::Arc;
use symphonia_script::vm::NativeValue;
use symphonia_script::{NativeCall as Call, Program, Width};

// Run a native scene from a world and a resource library, both optional.
// Main starts immediately. The optional second program is registered as event
// 42, so it can also run through SpawnEvent. Return the runtime for interactive
// tests, or specify an inline timeline for scenes with a fixed set of checks.
macro_rules! scene {
    (
        $(from $world:expr, $resources:expr;)?
        $(main: $($call:ident $args:tt),+;)?
        $(event: $($child:ident $params:tt),*;)?
        $(check $e:ident; $($rows:tt)+)?
    ) => {{
        let code = commands![$($($call $args),+)?];
        let child = commands![$($($child $params),*)?];
        let program = program(&code, &child);
        scene!(@observe scene!(@start program $(, $world, $resources)?) $(=> $e; $($rows)+)?)
    }};
    (@start $program:ident) => { runtime($program, Default::default(), Default::default()) };
    (@start $program:ident, $world:expr, $resources:expr) => {
        runtime($program, $resources, $world)
    };
    (@observe $start:expr) => { $start };
    (@observe $start:expr => $e:ident; $($rows:tt)+) => {{
        let $e = &mut $start;
        checkpoints!($e; $($rows)+);
    }};
}

fn record_results<T>(code: &mut Vec<u16>, calls: &[(Call, &[i32], T)]) {
    for (slot, &(call, args, _)) in calls.iter().enumerate() {
        native(code, call, args);
        save_result(code, 0x100 + slot as u16 * 4);
    }
}

#[track_caller]
fn assert_results<T: std::fmt::Debug + PartialEq>(
    calls: &[(Call, &[i32], T)],
    read: impl Fn(u16) -> T,
) {
    for (slot, (call, args, expected)) in calls.iter().enumerate() {
        let actual = read(0x100 + slot as u16 * 4);
        assert_eq!(&actual, expected, "call {slot} {call:?} {args:?}");
    }
}

#[test]
fn skit_media_ready_clock_audio_and_drain_have_separate_boundaries() {
    let mut events = preparing_skit_voice();
    assert!(matches!(events.audio(), [AudioCommand::StopVoice]));
    for tick in 1..=10 {
        assert!(
            !events.after(1).main_finished(),
            "PlayVoice must await playback readiness"
        );
        assert_eq!(
            events.audio().len(),
            1,
            "voice started before ready at {tick}"
        );
        assert_eq!(events.media().position(tick), 0);
    }
    assert!(events.after(1).main_finished());
    assert!(matches!(
        events.audio(),
        [
            AudioCommand::StopVoice,
            AudioCommand::Named(NamedAudioCommand::Voice {
                sound, sample_rate: Some(32000), ..
            })
        ] if sound.as_str() == "audio/sounds/test/skit-line"
    ));
    events.after(1);
    let media = events.media();
    assert_eq!(media.position(12), 1);
    assert!(
        !media.finished(71),
        "nominal sample EOF must not release the buffered stream"
    );
    assert!(media.finished(82));
    assert_eq!(
        media.position(82),
        100,
        "the media position stops at the authored sample count"
    );
    assert_eq!(events.audio().len(), 2, "audio starts only once");
}

#[test]
fn skit_portraits_move_scale_and_fade_independently_until_the_scripted_actor_arrives() {
    use resonance_content::skit::{PortraitAsset, SkitCatalog, document::portraits};

    let mut catalog = SkitCatalog::default();
    let key = portraits::Key::new("portraits/test/idle").unwrap();
    let definition = portraits::Document {
        images: vec![portraits::Cutout {
            name: "base".into(),
            image: "portrait.ktx2".into(),
            size: [8; 2],
        }],
        tracks: Default::default(),
    };
    let images = definition.images.clone();
    catalog.portrait_catalogue =
        resonance_content::resources::Catalogue::new([(key.clone(), definition)]).unwrap();
    catalog.native_portraits.portraits =
        Arc::new(resonance_content::resources::NativeBindings::new([(1, key)]).unwrap());
    catalog.portraits.insert(
        catalog.native_portrait(1).unwrap(),
        PortraitAsset {
            size: [8; 2],
            scale: [1; 2],
            images,
            tracks: Default::default(),
        },
    );
    let code = commands![
        CreatePortrait(1, 1, 200, 200, -1, -1, 0, 255, 255, 255, 255, 1, -1),
        CreatePortrait(2, 1, 320, 180, -1, -1, 0, 255, 255, 255, 255, 1, -1),
        SetActorPosition(2, 420, 200, 0),
        // The 375-unit spatial distance sets the speed for a 300-unit planar slide.
        MoveActor(1, -100, 200, 225, i32::MIN | 100),
        MoveActor(2, 420, 420, 0, 2),
        SetActorProperty(1, 15, -8),
        SetActorProperty(2, 30, 75),
        SetActorProperty(2, 31, 50),
        GetActorProperty(2, 31),
        YieldCommand(4, 1),
        DespawnActor(1),
    ];
    let mut events = run_main(
        &code,
        ResourceLibrary {
            skits: Some(Arc::new(catalog)),
            ..Default::default()
        },
        {
            let mut world = GameWorld::default();
            world.skit = Some(Default::default());
            world
        },
    );
    fn portrait(events: &EventRuntime, slot: u8) -> &skit::Portrait {
        &events.world.skit.as_ref().unwrap().portraits[&slot]
    }
    checkpoints! { events;
        now: portrait(&events, 1).position => [420., 200., 0.],
            portrait(&events, 1).drawn_position => [320., 180.], events.result() => 50;
        after(1): portrait(&events, 0).opacity => 247. / 255., portrait(&events, 1).scale => 0.75,
            portrait(&events, 1).drawn_position => [420., 202.];
        after(39): portrait(&events, 0).opacity => 0.,
            portrait(&events, 0).drawn_position => [50., 200.],
            portrait(&events, 1).drawn_position => [420., 280.];
        after(40): portrait(&events, 0).position => [-100., 200., 0.];
        after(1): !events.main_finished();
        after(1): events.main_finished(), events.world.skit.as_ref().unwrap().portraits.len() => 1,
            portrait(&events, 1).drawn_position => [420., 364.];
    }
}

fn preparing_skit_voice() -> EventRuntime {
    use resonance_content::{
        resources::{Catalogue, NativeBindings},
        skit::document,
    };
    let key = document::Key::new("skits/test/conversation").unwrap();
    let sound = resonance_content::sound::Key::new("audio/sounds/test/skit-line").unwrap();
    let definition: document::Definition = serde_json::from_value(serde_json::json!({
        "script":"skits/test/conversation/scenario.sym"
    }))
    .unwrap();
    let mut media = resonance_content::skit::SkitCatalog {
        definitions: Catalogue::new([(key.clone(), definition)]).unwrap(),
        voice_bindings: NativeBindings::new([(42, sound.clone())]).unwrap(),
        ..Default::default()
    };
    media.voices.insert(
        sound,
        resonance_content::skit::SkitMedia {
            voice: Some(resonance_content::field_audio::Voice {
                path: "audio/speech/line.flac".into(),
                frames: 32000,
                sample_rate: 32000,
                source_sample_rate: 32000,
                channels: 1,
            }),
            frames: 32000,
            sample_rate: 32000,
        },
    );
    let mut world = GameWorld::default();
    world.skit = Some(resonance_events::skit::Scene {
        definition: Some(key),
        ..Default::default()
    });
    run_main(
        &commands![PlayVoice(42)],
        ResourceLibrary {
            skits: Some(Arc::new(media)),
            ..Default::default()
        },
        world,
    )
}

#[test]
fn stopping_a_preparing_skit_track_cancels_its_pending_audio() {
    // A background task can replace/stop media before the foreground PlayVoice
    // wait resumes. A deferred voice must remain owned by that media instance.
    let mut events = preparing_skit_voice();
    events.after(5);
    events.world.skit.as_mut().unwrap().media = None;
    assert!(events.after(20).main_finished());
    assert!(matches!(events.audio(), [AudioCommand::StopVoice]));
}

#[test]
fn cancelling_a_preparing_skit_does_not_start_audio_on_later_updates() {
    let mut events = preparing_skit_voice();
    assert!(events.after(5).world.skit.as_ref().unwrap().media.is_some());
    assert!(matches!(events.audio(), [AudioCommand::StopVoice]));

    events.cancel();
    events.world.audio_commands.clear();
    events.after(6);

    assert_eq!(events.tick(), 11);
    assert!(
        events.audio().is_empty(),
        "cancelled media must not emit its deferred voice on later updates"
    );
    assert!(events.world.skit.as_ref().unwrap().media.is_none());
}

#[test]
fn carried_weapon_identity_survives_attach_and_throw_in_one_script_update() {
    for model in symphonia_constants::FieldEquipmentModelId::ALL {
        for character in 1..=9 {
            for slot in 0..8 {
                let owner = 100 + character as i32;
                let mut world = GameWorld::default();
                let body = character + 1000;
                let mut carrier = Actor::new(body, [0.; 3]);
                carrier.native_resource = Some(character);
                let mut prop = Actor::new(2000, [0.; 3]);
                prop.native_resource = Some(model.raw());
                world.insert_actor(owner, carrier);
                world.insert_actor(500, prop);
                let resources =
                    model_resources(body, named_model((0..8).map(|slot| format!("kk{slot:02}"))));
                let events = scene! {
                    from world, resources;
                    main: AttachActorToMember(500, owner, slot),
                        AttachActorToMember(500, owner, -1);
                };
                let prop = events.actor(500);
                assert!(prop.attachment.is_none());
                assert_eq!(
                    prop.field_weapon,
                    Some(FieldWeapon {
                        character: symphonia_constants::PartyCharacterId::try_from(character)
                            .unwrap(),
                        slot: slot as u8
                    })
                );
            }
        }
    }
}

#[test]
fn scripted_props_on_weapon_joints_do_not_acquire_equipment_identity() {
    for resource in [
        68197,      // Classroom buckets.
        0xffee0004, // Genis's flute in the Aska sequence.
        0xffee0000, // Flanoir's snow-bunny charm.
        131308,     // Specific wooden sword.
        131359, 131360, 131421, 131422, 131441, 131442, // Story swords and effects.
        999,    // Unclassified/mod-added model.
    ] {
        for character in 1..=9 {
            let mut world = actor_world(100, character);
            world.insert_actor(500, Actor::new(resource, [0.; 3]));
            let resources = model_resources(character, named_model(["kk00"]));
            let events = scene! { from world, resources; main: AttachActorToMember(500, 100, 0); };
            let prop = events.actor(500);
            assert_eq!(prop.field_weapon, None, "model {resource}");
            let attachment = prop.attachment.as_ref().unwrap();
            assert_eq!(attachment.actor, 100);
            assert_eq!(attachment.bone, "kk00");
        }
    }
}

fn field_world() -> GameWorld {
    let mut world = GameWorld::default();
    world.current_field =
        Some(resonance_content::field::document::Key::new("fields/scene-95").unwrap());
    world
}

fn actor_world(id: i32, model: u32) -> GameWorld {
    let mut world = GameWorld::default();
    world.insert_actor(id, Actor::new(model, [0.; 3]));
    world
}

// Seed the actor map directly when the scenario does not register instances.
fn raw_actor_world(id: i32, actor: Actor) -> GameWorld {
    let mut world = GameWorld::default();
    world.actors.insert(id, actor);
    world
}

fn walking_player(target_x: f32) -> GameWorld {
    let mut actor = Actor::new(1, [0.; 3]);
    actor.motion = Some(ActorMotion {
        target: [target_x, 0., 0.],
        speed: 4.,
    });
    let mut world = raw_actor_world(1, actor);
    world.input_enabled = true;
    world.controlled_actor = 1;
    world
}

fn controlled_world() -> GameWorld {
    let mut world = GameWorld::default();
    world.input_enabled = true;
    world
}

#[test]
fn node_position_queries_and_setters_use_local_coordinates_and_preserve_rotation() {
    let mut code = Vec::new();
    native(&mut code, Call::YieldCommand, &[0, 1]);
    let cases = [
        (0, [0, 0, 0], [10, -20, 30]),
        (1, [4, 5, 6], [10, -20, 30]),
        (3, [0, 90, 0], [0, 0, 0]),
        (0, [0, 0, 0], [4, 5, 6]),
        (1, [7, 8, 9], [4, 5, 6]),
        (2, [0, 0, 0], [0, 90, 0]),
    ];
    for (case, &(operation, target, _)) in cases.iter().enumerate() {
        native(
            &mut code,
            Call::TransformActorNode,
            &[operation, 1, 1, target[0], target[1], target[2]],
        );
        for axis in 0..3 {
            code.extend([0x1200, 0x100 + (case * 12 + axis * 4) as u16]);
            native(&mut code, Call::ReadResultRegister, &[axis as i32]);
            code.extend([0x3010, 0x3000]);
        }
    }
    code.push(0x20ff);
    let body = skeletal_model(&[
        ("root", None, [100.; 3]),
        ("section", Some(0), [10.75, -20.5, 30.9]),
    ]);
    let resources = model_resources(1, body);
    let mut world = field_world();
    world.input_enabled = true;
    world.insert_actor(1, Actor::new(1, [1000.; 3]));
    let mut events = run_main(&code, resources, world);
    events.after(1);
    let model = events.world.field_model_actor(1).unwrap();
    assert!(model.appearance.bone_adjustments.is_empty());
    for (case, &(_, _, expected)) in cases.iter().enumerate() {
        let base = 0x100 + case as u16 * 12;
        let actual: [i32; 3] = std::array::from_fn(|axis| events.scalar(base + axis as u16 * 4));
        assert_eq!(actual, expected, "node transform {case}");
    }
    let adjustment = &events.actor(1).appearance.bone_adjustments[&1];
    assert!(adjustment.translation.as_ref().unwrap().absolute);
    assert_eq!(adjustment.translation(events.tick()), [7., 8., 9.]);
    assert_eq!(adjustment.sample(events.tick()), [0., 90., 0.]);
}

#[track_caller]
fn interactive_effect(setup: &[u16], interaction: &[u16]) -> EventRuntime {
    let world = controlled_world();
    runtime(program(setup, interaction), Default::default(), world)
}

#[track_caller]
fn cast(args: [i32; 18], properties: &[(i32, i32)], on_confirm: &[u16]) -> EventRuntime {
    let mut setup = Vec::new();
    native(&mut setup, Call::CreateEffectEmitter, &args);
    for &(property, value) in properties {
        native(
            &mut setup,
            Call::SetActorProperty,
            &[args[0], property, value],
        );
    }
    setup.push(0x20ff);
    interactive_effect(&setup, on_confirm)
}

fn emitter_camera() -> camera::CameraRig {
    let mut camera = camera::CameraRig::default();
    camera.cameras[0].follow = true;
    camera.cameras[0].axes = [false; 3];
    camera.cameras[0].actor = 500;
    camera
}

fn emitter(preset: i32, speed: i32, parameters: &[i32]) -> [i32; 18] {
    let mut args = [0; 18];
    args[0] = 500;
    args[5] = preset;
    args[7] = speed;
    args[8..8 + parameters.len()].copy_from_slice(parameters);
    args
}

const SPAWN_ENEMY: (Call, &[i32]) = (
    Call::SpawnEnemyActor,
    &[90, 0, 0, 50, 0, 0, 0, 2, 4, 42, 1, 0, 1, 1, 600, 0],
);

fn enemy_resources() -> ResourceLibrary {
    bound_model(1, 1, model([12, 36], 20))
}

#[test]
fn textured_emitters_require_their_images_before_creation() {
    for kind in [40, 70] {
        let setup = commands![CreateEffectEmitter(..emitter(kind, 5, &[100, 40]))];
        let program = program(&setup, &[0x20ff]);
        assert!(
            EventRuntime::with_state(
                program.clone(),
                Arc::new(Default::default()),
                controlled_world(),
                Default::default()
            )
            .is_err()
        );
        let mut world = controlled_world();
        world.effect_textures.extend([(0, (100, 0)), (1, (101, 0))]);
        let events = runtime(program, Default::default(), world);
        assert!(!events.actor(500).visible);
    }
}

#[test]
fn projectiles_report_completion_to_the_waiting_script() {
    let projectile: &[i32] = &[100, 40, 0, -400, 100, 0, 0, 0, 0, 100];
    let query = commands![GetActorProperty(500, 33)];
    for (kind, parameters, phase) in [
        (10, projectile, 2),
        (37, &[100, 34, 40, 0, 100, 0, 0, 0, 0, 100], 1),
        (61, projectile, 2),
        (66, projectile, 3),
        (56, &[101, 20, 4, -4, 100, 0, 0], 2),
    ] {
        let mut events = cast(emitter(kind, 5, parameters), &[], &query);
        let result = events.after(20).confirm(1).result();
        assert_eq!(result, phase, "emitter {kind}");
        finish_effects(&mut events);
    }
}

#[track_caller]
fn charged_emitter(args: [i32; 18]) -> EventRuntime {
    let charge = commands![
        SetActorProperty(500, 33, 1),
        YieldCommand(0, 20),
        GetActorProperty(500, 33),
    ];
    cast(args, &[], &charge)
}

#[test]
fn charged_light_waits_for_release_then_reports_completion() {
    let mut events = charged_emitter(emitter(58, 10, &[0, 100, 0, -5, 100]));
    checkpoints! { events;
        after(10): events.actor(500).position => [0.; 3];
        confirm(25): events.actor(500).position => [100., 0., 0.], events.result() => 3;
    }
    finish_effects(&mut events);
}

#[test]
fn staged_glow_can_restart_after_reporting_completion() {
    let mut events = charged_emitter(emitter(4, 0, &[]));
    for _ in 0..2 {
        assert_eq!(events.confirm(25).result(), 2);
    }
}

#[test]
fn releasing_lights_reuses_existing_particles_and_eventually_finishes() {
    let lights = &[100, 12, 10, 10, 0, 100, 0, 500, 0, 100];
    for (args, release) in [
        (emitter(65, 5, lights), 2),
        (emitter(68, 5, lights), 2),
        (emitter(73, 200, &[101, 50, 15, 15, 0, 20, 200, 0, 2]), 1),
    ] {
        let resources = ResourceLibrary {
            rising_light_destination: Some([500., 0., 100.]),
            ..Default::default()
        };
        let mut events = scene! {
            from controlled_world(), resources;
            main: CreateEffectEmitter(..args);
            event: SetActorProperty(500, 33, release);
        };
        events.after(30);
        let ids: std::collections::BTreeSet<_> = events.world.billboards.keys().copied().collect();
        assert!(!ids.is_empty());
        assert!(events.trigger(42, true).unwrap());
        for _ in 0..180 {
            let live = &events.after(1).world.billboards;
            assert!(live.keys().all(|id| ids.contains(id)));
        }
        finish_effects(&mut events);
    }
}

#[test]
fn cloud_and_flame_cleanup_uses_the_setting_at_removal() {
    for (kind, phase) in [(25, 0), (59, 0), (59, 1), (59, 2)] {
        for cleanup in [0, 1] {
            let mut args = if kind == 25 {
                emitter(kind, 0, &[60, 57])
            } else {
                emitter(kind, 8, &[69, 35, 25, 300, 120, 100, 150, -16, 0])
            };
            args[17] = 1 - cleanup;
            let remove = commands![SetActorProperty(500, 122, cleanup), DespawnActor(500)];
            let mut events = cast(args, &[(33, phase)], &remove);
            assert!(events.after(9).has_particles());
            assert_eq!(
                !events.confirm(4).has_particles(),
                phase == 0 && cleanup == 1,
                "emitter {kind}, phase {phase}, cleanup {cleanup}"
            );
            finish_effects(&mut events);
        }
    }
}

#[test]
fn model_trail_reports_completion_and_retires_its_copies() {
    let mut input = emitter(50, 0, &[0, 4, 0, 0, 100, 0, 0]);
    input[4] = 1;
    let mut events = scene! {
        from controlled_world(), enemy_resources();
        main: CreateEffectEmitter(..input);
        event: GetActorProperty(500, 33);
    };
    checkpoints! { events;
        after(4): !events.actor(500).visible, !events.world.model_particles.is_empty();
        confirm(1): events.result() => 2;
    }
    finish_effects(&mut events);
}

#[test]
fn genis_fireball_travels_and_its_trail_finishes_after_the_emitter_is_removed() {
    const FLIGHT: u32 = 80;
    let mut input = emitter(51, 0, &[100, FLIGHT as i32]);
    input[1..4].copy_from_slice(&[100, 60, 40]);
    let cancel = commands![DespawnActor(input[0])];
    let mut events = cast(input, &[], &cancel);
    events.after(FLIGHT / 2);
    let midpoint = events.actor(input[0]).position;
    let near = |position: [f32; 3], target: [f32; 3]| {
        position
            .into_iter()
            .zip(target)
            .all(|(a, b)| (a - b).abs() < 0.01)
    };
    assert!(near(midpoint, [50., 30., 20.]));
    assert!(events.particles().any(|p| p.position[0] > midpoint[0]));
    assert!(
        events
            .particles()
            .any(|p| p.alpha(events.tick()) < f32::from(p.rgba[3]))
    );
    events.after(FLIGHT / 2);
    assert!(near(events.actor(input[0]).position, [0.; 3]));
    finish_effects(&mut events);

    let mut events = cast(input, &[], &cancel);
    assert!(events.after(5).has_particles());
    assert!(!events.confirm(1).has_actor(input[0]));
    assert!(events.after(2).has_particles());
    finish_effects(&mut events);

    let extend = commands![SetActorProperty(input[0], 114, 200)];
    let mut events = cast(input, &[], &extend);
    assert!(events.after(FLIGHT).trigger(42, true).unwrap());
    finish_effects(&mut events);
    assert!(near(events.actor(input[0]).position, [0.; 3]));
}

#[test]
fn script_can_enable_and_disable_a_pushable_model_after_spawn() {
    let world = actor_world(5000, 267);
    let mut events = scene! {
        from world, Default::default();
        main: SetActorProperty(5000, 19, 3), GetActorProperty(5000, 19);
        event: SetActorProperty(5000, 19, 2);
    };
    assert_eq!(events.result(), 1);
    assert!(events.actor(5000).pushable);
    assert_eq!(events.actor(5000).radius, 50.);
    events.world.input_enabled = true;
    assert_eq!(events.confirm(1).result(), 1);
    assert!(!events.actor(5000).pushable);
}

#[test]
fn ordinary_locomotion_replaces_same_slot_from_a_block_animation_bank() {
    use resonance_content::field::FIELD_SERVICE_MOTION_RESOURCE_BASE;
    use resonance_events::animation::{AnimationSource, slot};
    for (slot, speed) in [(slot::WALK, 4), (slot::RUN, 8)] {
        let mut actor = Actor::new(1, [0.; 3]);
        actor.animation = Some(Animation {
            source: AnimationSource::Resource,
            ..Animation::new(FIELD_SERVICE_MOTION_RESOURCE_BASE + 1, slot, 20, 0)
        });
        let mut world = controlled_world();
        world.controlled_actor = 1;
        world.insert_actor(1, actor);
        let resources = model_resources(1, model([slot], 30));
        let mut events = scene! { from world, resources; main: MoveActor(1, 0, -100, 0, speed); };
        events.after(1);
        let animation = events.animation(1);
        assert_eq!(animation.source, AnimationSource::Model);
        assert_eq!(animation.resource, 1);
        assert_eq!(animation.slot, slot);
    }
}

#[test]
#[ignore = "requires locally cooked party definitions; no devices"]
fn battle_rules_survive_saves_and_are_captured_when_an_encounter_starts() {
    let (mut world, resources) = cooked_party();
    world.input_enabled = true;
    let setup = commands![
        ConfigureBattleRules(0, 0x1234),
        ConfigureBattleRules(1, 0x20),
        ConfigureBattleRules(2, 2),
        ConfigureBattleRules(3, -25),
        ConfigureBattleRules(4, 50),
        ConfigureBattleRules(5, -1),
    ];
    let battle = commands![ConfigureBattleRules(5, -1), StartBattleSimple(30, 79, 0)];
    let mut events = runtime(program(&setup, &battle), resources, world);
    let expected = battle::Rules {
        modifiers: 0x1234,
        disabled_commands: 0x20,
        coliseum: true,
        attack_adjustment: -25,
        defense_adjustment: 50,
        intelligence_adjustment: -1,
    };
    let saved = serde_json::to_vec(events.party()).unwrap();
    events.world.party = Some(serde_json::from_slice(&saved).unwrap());
    assert_eq!(events.party().battle_rules, expected);
    assert_eq!(events.confirm(1).result(), -1);
    let request = events.world.battle_request.as_ref().unwrap();
    events.world.party.as_mut().unwrap().battle_rules = Default::default();
    assert_eq!(request.rules, expected);
}

#[test]
#[ignore = "requires locally cooked party definitions; no devices"]
fn short_battle_command_waits_for_and_returns_the_real_outcome() {
    let (world, resources) = cooked_party();
    let library = resources.library.as_ref().unwrap();
    for (flags, outcome, defeat) in [
        (0, battle::Outcome::Victory, battle::DefeatPolicy::GameOver),
        (
            1,
            battle::Outcome::Defeat,
            battle::DefeatPolicy::ResumeEvent,
        ),
    ] {
        let mut events = scene! {
            from party_world(world.party.clone().unwrap()), resources.clone();
            main: StartBattleSimple(30, 79, flags), SetEventBit(123);
        };
        let request = events.world.battle_request.clone().unwrap();
        assert_eq!(
            request.setup,
            native_formation(library, 30, 79, defeat).unwrap()
        );
        assert!(!events.after(3).flag(123));
        request.complete(outcome).unwrap();
        events.world.battle_request = None;
        checkpoints! { events;
            after(1): events.result() => outcome as i32, events.scalar(0x24) => outcome as i32,
                !events.flag(123);
            after(1): events.flag(123);
        }
    }
}

#[test]
#[ignore = "requires locally cooked party definitions; no devices"]
fn empty_slots_in_party_reunion_do_not_abort_the_event() {
    let (mut world, resources) = cooked_party();
    let library = resources.library.as_ref().unwrap().clone();
    let character = |id| character_key(&library, id);
    world.party.as_mut().unwrap().formation = [1, 4].map(character).into();
    let lookup = run_main(
        &commands![FindPartyMember(0x10007)],
        resources.clone(),
        world,
    );
    let empty = lookup.result();
    assert_eq!(empty, 0);
    let mut world = lookup.world;
    for (operation, args, expected) in [
        (Call::SetCharacterCostume, vec![empty, -1], 0),
        (Call::SetCharacterCostume, vec![empty, 0], 0),
        (Call::RemovePartyMember, vec![empty], 1),
    ] {
        let events = run_main(&script(&[(operation, &args)]), resources.clone(), world);
        assert_eq!(events.result(), expected);
        world = events.world;
    }
    let events = scene! {
        from world, resources;
        main: AddPartyMember(2),
            AddPartyMember(0),
            AddPartyMember(3),
            AddPartyMember(0),
            AddPartyMember(9),
            AddPartyMember(0),
            SetEventBit(123);
    };
    let party = events.party();
    assert_eq!(party.formation, [1, 4, 2, 3, 9].map(character));
    assert_eq!(party.field_leader, Some(character(1)));
    assert_eq!(events.result(), 1);
    assert!(events.flag(123));
}

#[test]
#[ignore = "requires locally cooked party definitions; no devices"]
fn rebuilding_the_party_restores_its_leader_before_returning_field_control() {
    let resources = modeled_party_resources();
    let session = resources.session_data.as_ref().unwrap();
    let library = resources.library.as_ref().unwrap().clone();
    let owners = [1, 4].map(|id| character_key(&library, id));
    let mut party = party::Party::new(session, Default::default()).unwrap();
    party.formation = owners.to_vec();
    party.field_leader = Some(owners[1].clone());
    let body = resources
        .costume_model(&party.member(&owners[0]).unwrap().costume)
        .unwrap();
    let mut world = party_world(party);
    world.controlled_actor = 1;
    let mut actor = Actor::new(body, [20., 30., 40.]);
    actor.character = Some(owners[0].clone());
    actor.party_member = true;
    world.insert_actor(1, actor);
    let events = scene! {
        from world, resources;
        main: RemovePartyMember(1),
            RemovePartyMember(4),
            AddPartyMember(0),
            AddPartyMember(3),
            AddPartyMember(1),
            SelectPartyMember(CONTROLLED_ACTOR),
            SetEventBit(123);
    };
    let party = events.party();
    checkpoints! { events;
        now: party.formation => [3, 1].map(|id| character_key(&library, id)),
            party.field_leader => Some(library.native_key(3).unwrap()),
            events.world.controlled_actor => 3, events.actor(3).position => [20., 30., 40.],
            events.flag(123);
    }
}

#[test]
fn scripted_enemy_reaction_returns_the_previous_mode_and_reads_its_current_value() {
    let main = script(&[
        SPAWN_ENEMY,
        (Call::SetActorProperty, &[90, 54, -1]),
        (Call::SetActorProperty, &[90, 56, 5]),
        (Call::SetActorProperty, &[90, 56, 13]),
    ]);
    let resources = enemy_resources();
    let child = commands![GetActorProperty(90, 56)];
    let mut events = runtime(program(&main, &child), resources, GameWorld::default());
    assert_eq!(events.result(), 5);
    assert_eq!(
        events.enemy(90).stun_effect(),
        Some(effect::StunEffect::Lightning)
    );
    events.world.input_enabled = true;
    assert_eq!(events.confirm(1).result(), 13);
}

#[test]
fn offscreen_enemies_finish_scripted_moves_and_onscreen_enemies_patrol_during_block_grips() {
    let mut camera = camera::CameraRig::default();
    camera.current_mut().target = [0., 1000., 0.];
    camera.target = camera.current().target;
    let mut world = controlled_world();
    world.field_camera = Some(camera);
    let mut events = scene! {
        from world, enemy_resources();
        main: SpawnEnemyActor(90, 0, 0, 5000, 1000, 0, 0, 2, 4, 42, 1, 3, 0, 0, 600, 0),
            SetActorProperty(90, 67, 3);
        event: MoveActor(90, 5010, 1000, 0, 2), GetActorProperty(90, 67);
    };
    let actor = events.actor_mut(90);
    actor.path.count = 1;
    actor.path.points[0] = [5100., 1000., 0.];
    checkpoints! { events;
        after(10): events.actor(90).position => [5000., 1000., 0.];
        confirm(7): events.result() => 1, events.actor(90).position => [5010., 1000., 0.];
    }
    events.world.input_enabled = false;
    events.world.grabbed_block = Some(5000);
    assert_eq!(events.after(5).actor(90).position, [5010., 1000., 0.]);

    let actor = events.actor_mut(90);
    actor.position = [0., 1000., 0.];
    actor.path.points[0] = [100., 1000., 0.];
    events.after(5);
    let during_grip = events.actor(90).position;
    assert!(during_grip[0] > 0.);
    events.world.mapped_input_disabled = true;
    assert_eq!(events.after(5).actor(90).position, during_grip);

    events.world.grabbed_block = None;
    events.world.mapped_input_disabled = false;
    assert_eq!(events.after(5).actor(90).position, during_grip);
    events.world.input_enabled = true;
    assert!(events.after(5).actor(90).position[0] > during_grip[0]);
}

#[test]
fn actor_blend_properties_preserve_all_modes_and_particle_inheritance() {
    use effect::Blend;
    let particle_modes = [
        Some(Blend::Alpha),
        Some(Blend::Additive),
        Some(Blend::Subtractive),
        None,
        Some(Blend::Alpha),
        Some(Blend::Additive),
        Some(Blend::Subtractive),
        Some(Blend::Previous),
    ];
    for mode in 0..8 {
        let world = raw_actor_world(102, Actor::empty([0.; 3]));
        let main = commands![
            SetActorProperty(102, 45, mode + 8),
            GetActorProperty(102, 45),
        ];
        let events = run_main(&main, ResourceLibrary::default(), world);
        assert_eq!(events.result(), mode);
        let blend = events.actor(102).blend.unwrap();
        assert_eq!(blend.particle_override(), particle_modes[mode as usize]);
    }

    // On Steam the script can change the emitter without replacing the
    // intrinsic model blend of the same actor.
    let mut world = GameWorld::default();
    let mut wing = Actor::empty([0.; 3]);
    wing.set_wings(resonance_events::WingStyle::Layered);
    world.actors.insert(102, wing);
    let main = commands![SetActorProperty(102, 45, 2), GetActorProperty(102, 45)];
    let resources = ResourceLibrary {
        particle_only_actor_blend: true,
        ..Default::default()
    };
    let events = run_main(&main, resources, world);
    assert_eq!(events.result(), 2);
    assert_eq!(events.actor(102).blend, Some(Blend::Additive));
}

#[test]
fn enemy_properties_update_patrol_and_preserve_script_flags() {
    for (property, value, previous, stored) in [
        (23, 3, 2, 3),
        (26, 3, 1, 3),
        (27, 1, 2, 1),
        (60, 3, 0, 1),
        (60, 2, 0, 0),
        (61, 3, 0, 1),
    ] {
        let resources = enemy_resources();
        let mut events = scene! {
            from GameWorld::default(), resources;
            main: SpawnEnemyActor(90, 0, 0, 50, 0, 0, 0, 2, 4, 42, 1, 1, 2, 0, 600, 0),
                SetActorProperty(90, property, value);
            event: GetActorProperty(90, property);
        };
        assert_eq!(events.result(), previous);
        let actor = events.actor_mut(90);
        match property {
            23 => assert_eq!(actor.enemy.as_ref().unwrap().normal_speed, 3.),
            26 => {
                assert_eq!(
                    actor.autonomy.as_ref().unwrap().behavior,
                    Behavior::Enemy(3)
                );
                actor.heading = 90.;
                actor.target_heading = 90.;
                actor.path.count = 1;
                actor.path.points[0] = [100., 0., 0.];
            }
            27 => assert_ne!(actor.enemy.as_ref().unwrap().random_turns, 0),
            60 | 61 => (),
            _ => unreachable!(),
        }
        events.world.input_enabled = true;
        assert_eq!(events.confirm(1).result(), stored);
        if property == 26 {
            assert!(events.after(10).actor(90).position[0] >= 70.);
        }
    }
}

#[test]
fn scenario_scripts_can_replace_a_projectile_stun_timer() {
    for (effect, duration) in [
        (effect::StunEffect::None, 240),
        (effect::StunEffect::Electric, 420),
        (effect::StunEffect::Lightning, 240),
        (effect::StunEffect::Ice, 240),
        (effect::StunEffect::Darkness, 240),
        (effect::StunEffect::TetheallaElectric, 300),
    ] {
        for replacement in [0, -1] {
            let main = script(&[SPAWN_ENEMY, (Call::SetActorProperty, &[90, 54, -1])]);
            let child = commands![SetActorProperty(90, 54, replacement)];
            let resources = enemy_resources();
            let mut events = runtime(program(&main, &child), resources, GameWorld::default());
            events.world.input_enabled = true;
            let enemy = events.actor_mut(90).enemy.as_mut().unwrap();
            enemy.pause_ticks = duration;
            enemy.reaction = effect;
            events.after(1);
            let enemy = events.enemy(90);
            let remaining = enemy.pause_ticks;
            assert!((duration - 1..=duration).contains(&remaining));
            assert_eq!(events.confirm(1).result(), i32::from(remaining - 1));
            for _ in 0..duration {
                events.after(1);
            }
            let enemy = events.enemy(90);
            assert_eq!(enemy.pause_ticks, replacement as i16);
            assert_eq!(enemy.stun_effect().is_some(), replacement != 0);
        }
    }
}

#[test]
fn enemy_pause_property_retains_negative_values_and_counts_down_positive_values() {
    for (value, expected) in [(-1, -1), (2, 2)] {
        let main = script(&[
            SPAWN_ENEMY,
            (Call::SetActorProperty, &[90, 54, value]),
            (Call::GetActorProperty, &[90, 54]),
        ]);
        let resources = enemy_resources();
        let world = controlled_world();
        let mut events = runtime(program_kind(&main, &[0x20ff], 0), resources, world);
        assert_eq!(events.result(), expected);
        let initial = events.actor(90).position;
        assert!(!events.contact_enemy(90).unwrap());
        for _ in 0..2 {
            assert_eq!(events.after(1).actor(90).position, initial);
        }
        if expected < 0 {
            assert_eq!(events.after(60).actor(90).position, initial);
            assert_eq!(i32::from(events.enemy(90).pause_ticks), -1);
            assert!(!events.contact_enemy(90).unwrap());
        } else {
            assert_eq!(events.enemy(90).pause_ticks, 0);
            assert!(events.contact_enemy(90).unwrap());
        }
    }
}

#[test]
fn native_item_changes_keep_the_sign_of_large_amounts() {
    let mut resources = modeled_party_resources();
    let item = menu_source::item(7);
    let data = Arc::make_mut(resources.session_data.as_mut().unwrap());
    data.items.get_mut(&item).unwrap().stack_limit = 255;
    let world = party_world(party::Party::new(data, Default::default()).unwrap());
    let events = scene! {
        from world, resources;
        main: ChangeItemCount(7, 220), ChangeItemCount(7, -1), ChangeItemCount(7, -200);
    };
    assert_eq!(events.world.party.unwrap().items[&item], 19);
}

#[test]
fn actor_exists_checks_the_formation_members_live_field_actor() {
    let resources = modeled_party_resources();
    let party =
        party::Party::new(resources.session_data.as_ref().unwrap(), Default::default()).unwrap();
    let owner = party.formation[0].clone();
    let mut code = Vec::new();
    native(&mut code, Call::FindPartyMember, &[0x10000]);
    code.extend([0x3000, 0x1200, 0x20, 0x3000, 0x4000]);
    code.push(0x2000 | Call::ActorExists as u16);
    code.push(0x20ff);
    let program = program(&code, &[0x20ff]);
    for (party_member, expected) in [(None, 0), (Some(false), 0), (Some(true), 1)] {
        let mut world = party_world(party.clone());
        if let Some(party_member) = party_member {
            let mut actor = Actor::new(1, [0.; 3]);
            actor.character = Some(owner.clone());
            actor.party_member = party_member;
            world.insert_actor(42, actor);
        }
        let events = runtime(program.clone(), resources.clone(), world);
        assert_eq!(events.result(), expected);
    }
}

#[test]
fn affinity_result_can_spawn_a_party_actor_and_a_separate_scene_copy() {
    let mut resources = modeled_party_resources();
    let party =
        party::Party::new(resources.session_data.as_ref().unwrap(), Default::default()).unwrap();
    let owner = menu_source::character(4);
    let model = resources
        .costume_model(&party.member(&owner).unwrap().costume)
        .unwrap();
    resources
        .models
        .get_mut(&model)
        .unwrap()
        .names
        .push("hand".into());
    let world = party_world(party);
    let mut code = vec![0x1200, 0x100];
    native(
        &mut code,
        Call::RankCharacterAffinity,
        &[0, 0, 0, 1, 0, 0, 0, 0, 0],
    );
    code.extend([0x3010, 0x3000]); // Save the character key for subsequent calls.
    let ranked = [0x1200, 0x100, 0x3000, 0x4000];
    for slot in [None, Some(1043)] {
        if let Some(slot) = slot {
            arg(&mut code, slot);
        } else {
            code.extend(ranked);
        }
        for value in [50, -100, 0, 200] {
            arg(&mut code, value);
        }
        code.extend(ranked);
        arg(&mut code, 0);
        arg(&mut code, 0);
        code.push(0x2000 | Call::SpawnActor as u16);
    }
    code.extend(ranked);
    arg(&mut code, 180);
    code.push(0x2000 | Call::SetActorHeading as u16);
    native(&mut code, Call::SpawnActor, &[3, 0, 0, 0, 0, 3, 0, 0]);
    arg(&mut code, 1043);
    code.extend(ranked);
    arg(&mut code, 0);
    code.push(0x2000 | Call::AttachActorToMember as u16);
    code.push(0x20ff);
    let events = run_main(&code, resources, world);
    checkpoints! { events;
        now: events.world.party_actor(&owner).unwrap() => Some(4),
            events.world.party_actor(&menu_source::character(3)).unwrap() => Some(3),
            events.actor(4).target_heading => 180., !events.actor(1043).party_member;
    }
    let attached = events.actor(1043).attachment.as_ref().unwrap();
    assert_eq!((attached.actor, attached.bone.as_str()), (4, "hand"));
    for slot in [4, 1043] {
        let actor = events.actor(slot);
        assert_eq!(actor.character.as_ref(), Some(&owner));
        assert_eq!(actor.model_resource(), Some(model));
    }
}

fn named_node_scenario(code: Vec<u16>, name: &[u8]) -> Vec<u8> {
    let mut bytes: Vec<_> = [4, 0, (4 + code.len()) as u16, 0]
        .into_iter()
        .chain(code)
        .flat_map(u16::to_be_bytes)
        .collect();
    bytes.extend(4_u32.to_be_bytes());
    bytes.extend(name);
    bytes.push(0);
    bytes
}

#[test]
fn named_nodes_use_the_active_costume_for_visibility_and_attachments() {
    use symphonia_script::message::TextEncoding::{ShiftJis, Utf8};
    for (name, encoded, encoding) in [
        ("sword", b"sword".as_slice(), ShiftJis),
        ("WARP_UP", b"warp_up".as_slice(), Utf8),
        ("_05_CS_A01", b"05_Cs_A01".as_slice(), Utf8),
        ("BAR_I00_02X2D_1", b"bar_i00_02-1".as_slice(), Utf8),
        (
            "XB5_XCC_XDE_XBC_XDE_XAA_XB8_XC4_01",
            "ｵﾌﾞｼﾞｪｸﾄ01".as_bytes(),
            Utf8,
        ),
        ("spine-03", b"Bone_sebone03".as_slice(), ShiftJis),
        (
            "ｵﾌﾞｼﾞｪｸﾄ04",
            b"\xb5\xcc\xde\xbc\xde\xaa\xb8\xc404".as_slice(),
            ShiftJis,
        ),
    ] {
        let mut code = vec![0x1200, 0x100];
        native(&mut code, Call::FindActorNode, &[9, 0]);
        code.extend([0x3010, 0x3000]);
        arg(&mut code, 9);
        code.extend([0x1200, 0x100, 0x3000, 0x4000]);
        arg(&mut code, 0);
        code.push(0x2000 | Call::SetActorNodeVisibility as u16);
        arg(&mut code, 10);
        arg(&mut code, 9);
        code.extend([0x1200, 0x100, 0x3000, 0x4000]);
        code.push(0x2000 | Call::AttachActorToMember as u16);
        code.push(0x20ff);
        let bytes = named_node_scenario(code, encoded);

        let mut actor = Actor::new(9, [0.; 3]);
        actor.appearance.model = Some(0);
        let resources = ResourceLibrary {
            joint_mappings: std::sync::Arc::new(
                [("Bone_sebone03".into(), "spine-03".into())].into(),
            ),
            models: [
                (9, named_model(["root", "coat", name])),
                (actor.model_resource().unwrap(), named_model(["root", name])),
            ]
            .into(),
            ..Default::default()
        };
        let mut world = GameWorld::default();
        world.insert_actor(9, actor);
        world.insert_actor(10, Actor::new(99, [0.; 3]));
        let (program, _) =
            Program::link_scenario_with_encoding(&bytes, vec![], &[], encoding).unwrap();
        let events = runtime(Arc::new(program), resources, world);
        assert_eq!(events.scalar(0x100), 1);
        let attachment = events.actor(10).attachment.as_ref().unwrap();
        assert_eq!(attachment.actor, 9);
        assert_eq!(attachment.bone, name);
        assert!(events.world.warnings.is_empty());
    }
}

#[test]
fn named_nodes_warn_once_when_a_mapped_joint_is_missing() {
    let mut code = vec![0x1200, 0x100];
    native(&mut code, Call::FindActorNode, &[9, 0]);
    code.extend([0x3010, 0x3000]);
    native(&mut code, Call::FindActorNode, &[9, 0]);
    code.push(0x20ff);
    let bytes = named_node_scenario(code, b"Bone_sebone03");
    let program = Arc::new(Program::decode(&bytes).unwrap());
    let resources = ResourceLibrary {
        joint_mappings: std::sync::Arc::new([("Bone_sebone03".into(), "spine-03".into())].into()),
        models: [(7, named_model(["root", "SPINE-03"]))].into(),
        ..Default::default()
    };
    let mut world = GameWorld::default();
    world.current_field =
        Some(resonance_content::field::document::Key::new("fields/node-warning").unwrap());
    world.insert_actor(9, Actor::new(7, [0.; 3]));
    let events = runtime(program.clone(), resources, world);
    assert_eq!(events.scalar(0x100), -1);
    assert_eq!(events.world.warnings.len(), 1);
    let message = events.world.warnings.first().unwrap();
    for context in [
        "Bone_sebone03",
        "spine-03",
        "actor 9",
        "model Some(7)",
        "fields/node-warning",
    ] {
        assert!(message.contains(context), "{message}");
    }
    let resources = model_resources(7, named_model(["BONE_SEBONE03", "bone_sebone03"]));
    let world = actor_world(9, 7);
    let events = runtime(program, resources, world);
    assert_eq!(events.scalar(0x100), -1);
    assert_eq!(events.world.warnings.len(), 1);
}

#[test]
#[ignore = "requires the retail costume and model catalogues"]
fn original_costumes_round_trip_each_characters_own_selectors() {
    use resonance_content::{appearance, field::document, resources::NativeBindings};
    use symphonia_script::vm::NativeAssetResolver;
    let library = Library::open(&asset_root(), &[]).unwrap();
    let models = library
        .document::<NativeBindings<document::Model>>(document::MODELS)
        .unwrap();
    let resources = ResourceLibrary {
        library: Some(library.clone()),
        ..Default::default()
    };
    for character in 1..=9 {
        let owner = character_key(&library, character);
        for selector in 0..if character == 9 { 4 } else { 5 } {
            let costume = resources
                .costume(&owner, &NativeValue::Scalar(selector))
                .unwrap();
            let asset = ResourceLibrary::asset(&costume);
            assert_eq!(
                resources
                    .project_native(asset.asset_ref().unwrap())
                    .unwrap(),
                selector
            );
            let model = appearance::costume_resource(character, selector as u8);
            assert_eq!(
                &resources.costume_model_key(&costume).unwrap(),
                models.target(model).unwrap()
            );
        }
    }
}

fn costume_library(
    owner: &characters::Key,
    outfits: &[(
        u32,
        &resonance_content::costumes::Key,
        &resonance_content::field::document::ModelKey,
    )],
) -> (tempfile::TempDir, Library) {
    use serde_json::json;
    menu_source::library_with(|root| {
        let mut selectors = std::collections::BTreeMap::new();
        for &(id, costume, body) in outfits {
            selectors.insert(id, costume);
            menu_source::write(
                root,
                &costume.entry_path(),
                &json!({"character": owner, "field": body}),
            )?;
            menu_source::write(
                root,
                &body.entry_path(),
                &json!({
                    "character":owner,"parts":[{"mesh":"models/field/fixture.glb"}]
                }),
            )?;
        }
        menu_source::write(
            root,
            "bindings/costumes.jsonc",
            &json!({(owner.as_str()):selectors}),
        )
    })
    .unwrap()
}

#[test]
fn costume_change_selects_a_body_and_survives_save() {
    use resonance_content::{costumes, field::document};
    let owner = menu_source::character(4);
    let original = costumes::Key::new("costumes/test-4").unwrap();
    let selected = costumes::Key::new("costumes/test-4-variant").unwrap();
    let base = document::ModelKey::new("models/field/costume-base").unwrap();
    let variant = document::ModelKey::new("models/field/costume-variant").unwrap();
    let (_source, library) =
        costume_library(&owner, &[(0, &original, &base), (255, &selected, &variant)]);
    let data = Arc::new(SessionData::load(&menu_source::files(&library).unwrap()).unwrap());
    let models = library.catalogue::<document::Model>().unwrap();
    let resource = |key: &document::ModelKey, hidden_nodes| {
        let handle = u32::try_from(models.resolve(key).unwrap()).unwrap();
        let body = ModelResource {
            key: Some(key.clone()),
            character: Some(owner.clone()),
            hidden_nodes,
            ..model([12], 20)
        };
        (handle, body)
    };
    let (base_handle, base_model) = resource(&base, Default::default());
    let (variant_handle, variant_model) = resource(&variant, [38].into());
    assert_eq!(base_handle, 0, "model zero is a genuine prepared body");
    let resources = ResourceLibrary {
        library: Some(library.clone()),
        session_data: Some(data.clone()),
        dynamic_resources: true,
        models: [(base_handle, base_model)].into(),
        ..Default::default()
    };
    let change_script = commands![SetCharacterCostume(4, 255)];
    let start = |resources: &ResourceLibrary, scenario| {
        let mut world = controlled_world();
        world.party = Some(party::Party::new(&data, Default::default()).unwrap());
        let mut actor = Actor::new(base_handle, [0.; 3]);
        actor.character = Some(owner.clone());
        actor.party_member = true;
        let mut cameo = actor.clone();
        cameo.party_member = false;
        world.insert_actor(40, cameo);
        world.insert_actor(4, actor);
        runtime(scenario, resources.clone(), world)
    };
    let direct = program(&change_script, &[0x20ff]);
    let current_costume = |e: &EventRuntime| e.party().member(&owner).unwrap().costume.clone();
    let mut events = start(&resources, direct.clone());
    let request = events.world.resource_requests.first().unwrap().clone();
    assert_eq!(request.action, ResourceAction::Prepare);
    assert_eq!(
        request.selection,
        document::ResourceSelection::Model {
            model: variant.clone(),
            binding: None
        }
    );
    let tick = events.tick();
    assert_eq!(
        events.after(3).tick(),
        tick,
        "cold preparation does not advance the scene"
    );
    assert!(!events.main_finished());
    assert_eq!(events.result(), 0);
    assert_eq!(current_costume(&events), original);
    assert_eq!(events.actor(4).model_resource(), Some(base_handle));
    events
        .install_resource(
            &request,
            ResourceLibrary {
                library: Some(library.clone()),
                models: [(variant_handle, variant_model)].into(),
                ..Default::default()
            },
        )
        .unwrap();
    assert!(events.after(1).main_finished());
    let asset = |key: &costumes::Key| {
        NativeValue::Asset(symphonia_script::authored::AssetReference {
            family: "costume".into(),
            key: key.as_str().into(),
        })
    };
    let resident = start(events.resources(), direct.clone());
    assert!(resident.main_finished());
    assert!(resident.world.resource_requests.is_empty());
    for events in [&events, &resident] {
        assert_eq!(events.value(0x20), asset(&original));
        assert_eq!(events.actor(4).resource, Some(base_handle));
        assert_eq!(events.actor(4).model_resource(), Some(variant_handle));
        assert_eq!(events.actor(4).appearance.hidden_nodes, [38].into());
        assert_eq!(
            events.actor(40).model_resource(),
            Some(base_handle),
            "a same-owner cameo retains its declared body"
        );
        assert!(events.actor(40).appearance.hidden_nodes.is_empty());
    }
    let body_arg = [0x1200, 0x100, 0x3000, 0x4000];
    let spawn = |code: &mut Vec<u16>, id, call: Call, model_arg, count| {
        arg(code, id);
        for index in 1..count {
            if index == model_arg {
                code.extend(body_arg);
            } else {
                arg(code, 0);
            }
        }
        code.push(0x2000 | call as u16);
    };
    let change = |mut code: Vec<u16>, body, costume| {
        code.extend(commands![SetCharacterCostume(4, costume)]);
        let (mut world, mut memory) = saved_world(&events);
        world.controlled_actor = 4;
        memory.write_value(0x100, Width::S32, &body).unwrap();
        let mut scene = from_memory(&code, events.resources().clone(), world, memory);
        scene.step().unwrap();
        scene
    };
    let mut code = Vec::new();
    let cameos = [
        (4, Call::SpawnActor, 5, 8),
        (41, Call::SpawnActor, 5, 8),
        (42, Call::CreateSceneActor, 5, 8),
        (43, Call::SpawnInteractionActor, 5, 8),
        (44, Call::SpawnEnemyActor, 10, 16),
        (45, Call::CreateRingStation, 5, 6),
    ];
    for (id, call, model_arg, count) in cameos {
        spawn(&mut code, id, call, model_arg, count);
    }
    native(&mut code, Call::SetCharacterCostume, &[4, 0]);
    let cameo = change(code, ResourceLibrary::asset(&base), 255);
    assert_eq!(cameo.world.party_actor(&owner).unwrap(), Some(4));
    for (id, call, _, _) in cameos {
        let actor = cameo.actor(id);
        assert_eq!(actor.model_resource(), Some(base_handle), "{call:?}");
        assert!(actor.appearance.hidden_nodes.is_empty(), "{call:?}");
    }
    let mut member = Vec::new();
    spawn(&mut member, 4, Call::SpawnActor, 5, 8);
    let dressed = change(member.clone(), ResourceLibrary::asset(&owner), 0);
    assert_eq!(dressed.actor(4).model_resource(), Some(base_handle));
    member.extend(body_arg);
    member.push(0x2000 | Call::SetPlayerModel as u16);
    let restored = change(member, ResourceLibrary::asset(&base), 255);
    assert_eq!(restored.actor(4).model_resource(), Some(variant_handle));
    let (world, memory) = saved_world(&events);
    let restored = from_memory(
        &commands![SetCharacterCostume(4, -1)],
        events.resources().clone(),
        world,
        memory,
    );
    assert_eq!(restored.value(0x20), asset(&selected));
    assert_eq!(current_costume(&restored), selected);
    let wrapped = program_record(&[0x20ff], &change_script, 0, 102);
    for (scenario, interaction) in [(direct, false), (wrapped, true)] {
        let mut cancelled = start(&resources, scenario);
        let handle = interaction.then(|| {
            let handle = start_authored_interaction(&mut cancelled, "test::main");
            cancelled.step().unwrap();
            handle
        });
        let pending = cancelled.world.resource_requests[0].operation.clone();
        let tick = cancelled.tick();
        if let Some(handle) = handle {
            cancelled.cancel_authored(handle).unwrap();
        } else {
            cancelled.cancel();
        }
        assert_eq!(pending.progress().outcome, Some(Outcome::Cancelled));
        assert!(cancelled.world.resource_requests.is_empty());
        cancelled.step().unwrap();
        assert_eq!(
            cancelled.tick(),
            tick + 1,
            "cancelled preparation releases its clock gate"
        );
        assert_eq!(current_costume(&cancelled), original);
        let actor = cancelled.actor(4);
        assert_eq!(actor.model_resource(), Some(base_handle));
        assert!(actor.appearance.hidden_nodes.is_empty());
    }
}

#[test]
fn ex_gem_query_returns_the_equipped_skill_and_updates_only_write_the_slot() {
    use serde_json::json;
    use std::collections::BTreeMap;

    let (_root, library) = menu_source::library_with(|root| {
        let mut bindings = BTreeMap::new();
        let mut levels = BTreeMap::new();
        for level in 1..=4 {
            let mut choices = Vec::new();
            for id in (level - 1) * 4 + 1..=level * 4 {
                let key = format!("ex-skills/choice-{id}");
                menu_source::write(root, &format!("{key}/skill.jsonc"), &json!({}))?;
                bindings.insert(id, key.clone());
                choices.push(key);
            }
            levels.insert(level, choices);
        }
        menu_source::write(root, "bindings/ex-skills.jsonc", &bindings)?;
        let path = menu_source::character(1).entry_path();
        let mut owner: serde_json::Value =
            serde_json::from_slice(&std::fs::read(root.join(&path))?)?;
        owner["ex"] = json!({"levels": levels, "compounds": []});
        menu_source::write(root, &path, &owner)
    })
    .unwrap();
    let files = menu_source::files(&library).unwrap();
    let session = Arc::new(SessionData::load(&files).unwrap());
    let skill = library
        .native_key::<resonance_content::ex_skills::Skill>(1)
        .unwrap();
    let (world, resources) = party_fixture(library, session);
    let mut code = Vec::new();
    native(&mut code, Call::ConfigureExGem, &[1, 0, 1, 1]);
    native(&mut code, Call::ConfigureExGem, &[1, 0, -1, 2]);
    native(&mut code, Call::ConfigureExGem, &[1, 1, 1, 2]);
    native(&mut code, Call::ConfigureExGem, &[1, 1, 0, 3]);
    code.extend([0x1200, 0x100]);
    native(&mut code, Call::ReadResultRegister, &[0]);
    code.extend([0x3010, 0x3000, 0x1200, 0x104]);
    native(&mut code, Call::ReadResultRegister, &[1]);
    // Retail scripts compare the returned skill key to its numeric selector.
    code.extend([0x0200, 1, 0, 0x3020, 0x3010, 0x3000]);
    native(&mut code, Call::YieldCommand, &[0, 1]);
    native(&mut code, Call::ConfigureExGem, &[1, 0, 2, 1]);
    code.push(0x20ff);
    let mut events = run_main(&code, resources, world);
    assert_eq!(events.scalar(0x100), 1);
    assert_eq!(events.scalar(0x104), 1);
    let error = format!("{:#}", events.step().unwrap_err());
    assert!(error.contains("EX skill does not match gem"), "{error}");
    let member = &events.party().members[0];
    assert_eq!(member.ex_gems, [1, 0, 0, 0]);
    assert_eq!(member.ex_skills, [Some(skill), None, None, None]);
}

#[test]
#[ignore = "requires locally cooked party definitions; no devices"]
fn script_collection_and_character_changes_survive_save_without_stale_shortcuts() {
    let files = common::files(&asset_root());
    let data = Arc::new(SessionData::load(&files).unwrap());
    let library = files.library().unwrap().clone();
    let resources = ResourceLibrary {
        library: Some(library),
        session_data: Some(data.clone()),
        text: Arc::new(resonance_content::session::GameText::load(&files).unwrap()),
        ..Default::default()
    };
    let owner = key::<characters::Entry>(&resources, 5);
    let first = key::<characters::Entry>(&resources, 1);
    let second = key::<characters::Entry>(&resources, 2);
    let arte = key::<resonance_content::arte::document::Entry>(&resources, 139);
    let title = key::<resonance_content::titles::Entry>(&resources, 262);
    let recipe = key::<resonance_content::cooking::Recipe>(&resources, 0);
    let figurine = key::<resonance_content::figurine::Figurine>(&resources, 50);
    let mut party = party::Party::new(&data, Default::default()).unwrap();
    let index = party.member_index(&owner).unwrap();
    party.members[index].techniques.insert(arte.clone());
    party.members[index]
        .disabled_techniques
        .insert(arte.clone());
    party.members[index].set_active_shortcuts([Some(arte.clone()), None, None, None]);
    let first_index = party.member_index(&first).unwrap();
    party.members[first_index]
        .arte_bindings
        .push(resonance_content::input::ArteBinding {
            chord: resonance_content::input::InputChord::shortcut(4).unwrap(),
            caster: Some(owner.clone()),
            technique: arte.clone(),
        });
    let events = scene! {
        from party_world(party), resources;
        main: ConfigureFigurine(0, 50),
            RecipeProficiency(1, 0, 3),
            LearnTitle(262),
            SetEquippedTitle(2, 262),
            ForgetTitle(262),
            ForgetTechnique(5, 139),
            GetTitle(2, 0);
    };
    assert_eq!(
        events.value(0x20),
        NativeValue::Asset(symphonia_script::authored::AssetReference {
            family: "title".into(),
            key: title.as_str().into()
        })
    );
    let restored = reload(&events, &commands![HasTechnique(5, 139)], &[0x20ff]);
    assert_eq!(restored.result(), 0);
    let party = restored.party();
    assert!(party.figurines.contains(&figurine));
    assert_eq!(party.member(&first).unwrap().cooking[&recipe], 8);
    assert_eq!(party.member(&second).unwrap().title, title);
    assert!(!party.member(&second).unwrap().titles.contains(&title));
    assert_eq!(party.member(&owner).unwrap().active_shortcuts()[0], None);
    assert!(
        !party
            .member(&owner)
            .unwrap()
            .disabled_techniques
            .contains(&arte)
    );
    assert!(party.member(&first).unwrap().assist_shortcuts()[0].is_none());
}

#[test]
fn figurine_bindings_take_precedence_over_spare_bank_flags() -> anyhow::Result<()> {
    use resonance_content::figurine;
    use serde_json::json;
    let key = figurine::Key::new("figurines/test")?;
    let (_root, library) = menu_source::library_with(|root| {
        menu_source::write(
            root,
            "models/previews/test/model.jsonc",
            &json!({"parts":[{"mesh":"models/previews/test/body.glb"}]}),
        )?;
        menu_source::write(
            root,
            &key.entry_path(),
            &json!({"number":297,"name":"Test","preview":"models/previews/test"}),
        )?;
        menu_source::write(root, figurine::BINDINGS, &json!({"296":key}))
    })?;
    let files = menu_source::files(&library)?;
    let session = Arc::new(SessionData::load(&files)?);
    let (world, resources) = party_fixture(library, session);
    let events = scene! {
        from world, resources;
        main: ConfigureFigurine(0, 327), ConfigureFigurine(0, 328), ConfigureFigurine(0, 296);
    };
    let restored = reload(&events, &commands![FieldSystem(5, 0)], &[0x20ff]);
    let party = restored.party();
    assert_eq!(party.figurine_reserved_flags, [327].into());
    assert_eq!(party.figurines, [key].into());
    assert!(party.figurine_book_complete);
    Ok(())
}

#[test]
#[ignore = "requires locally cooked party definitions; no devices"]
fn collection_services_track_discovery_and_preserve_awarded_completion() {
    let data = Arc::new(common::session(&asset_root()));
    let menu = data.rules.as_ref().unwrap().clone();
    let library = data.namespace.as_ref().unwrap().clone();
    let skits =
        resonance_content::skit::document::capture(&mut library.snapshot(), &|| false).unwrap();
    skits.validate().unwrap();
    let resources = ResourceLibrary {
        library: Some(library),
        session_data: Some(data.clone()),
        menu_data: Some(menu.clone()),
        ..Default::default()
    };
    let monster = key::<resonance_content::monster::Monster>(&resources, 29);
    let figurine = key::<resonance_content::figurine::Figurine>(&resources, 50);
    let group = i32::from(menu.monsters().unwrap().records[&monster].unseen_count_group);
    let mut party = party::Party::new(&data, Default::default()).unwrap();
    party.monsters = menu
        .monsters()
        .unwrap()
        .records
        .iter()
        .filter(|(key, _)| **key != monster)
        .map(|(key, _)| (key.clone(), party::MonsterKnowledge::default()))
        .collect();
    party.figurines = resources
        .namespace()
        .unwrap()
        .catalogue::<resonance_content::figurine::Figurine>()
        .unwrap()
        .iter()
        .map(|(key, _)| key.clone())
        .filter(|key| *key != figurine)
        .collect();
    use NativeValue::Scalar;
    let count = skits.preview_order.len() as i32;
    let first = ResourceLibrary::asset(&skits.preview_order[0]);
    let calls: &[(Call, &[i32], NativeValue)] = &[
        (Call::FieldSystem, &[2, group], Scalar(1)),
        (Call::ConfigureMonsterKnowledge, &[29, 63], Scalar(0)),
        (Call::FieldSystem, &[2, group], Scalar(0)),
        (Call::FieldSystem, &[4, 0], Scalar(1)),
        (Call::ConfigureMonsterKnowledge, &[29, 0], Scalar(63)),
        (Call::FieldSystem, &[4, 0], Scalar(0)),
        (Call::FieldSystem, &[7, 0], Scalar(1)),
        (Call::ConfigureMonsterKnowledge, &[29, 2], Scalar(0)),
        (Call::ConfigureMonsterKnowledge, &[29, -1], Scalar(2)),
        (Call::FieldSystem, &[2, group], Scalar(0)),
        (Call::ConfigureFigurine, &[0, 50], Scalar(0)),
        (Call::FieldSystem, &[5, 0], Scalar(1)),
        (Call::FieldSystem, &[8, 0], Scalar(1)),
        (Call::FieldSystem, &[9, 1], Scalar(0)),
        (Call::FieldSystem, &[6, 0], Scalar(1)),
        (Call::FieldSystem, &[9, 0], Scalar(1)),
        (Call::FieldSystem, &[6, 0], Scalar(0)),
        (Call::FieldSystem, &[10, 1], Scalar(1)),
        (Call::FieldSystem, &[11, 1], Scalar(1)),
        (Call::FieldSystem, &[1, 0], Scalar(9876)),
        (Call::GetReplaySkit, &[-1], Scalar(count)),
        (Call::GetReplaySkit, &[0], first),
        (Call::GetReplaySkit, &[count], Scalar(-1)),
        (Call::GetReplaySkit, &[-2], Scalar(-1)),
    ];
    let mut code = Vec::new();
    record_results(&mut code, calls);
    code.push(0x20ff);
    let mut world = party_world(party);
    world.played_ticks = 9876;
    let resources = ResourceLibrary {
        skits: Some(Arc::new(skits)),
        ..resources
    };
    let events = run_main(&code, resources, world);
    assert_results(calls, |address| events.value(address));
    let restored = reload(&events, &[0x20ff], &[0x20ff]);
    let party = restored.party();
    assert!(party.monster_book_complete && party.figurine_book_complete);
    assert!(!party.monsters[&monster].seen);
    assert!(party.monsters[&monster].scanned);
}

#[test]
#[ignore = "requires locally cooked party definitions; no devices"]
fn skit_prompt_control_survives_save_and_follows_control_handoff() {
    let prompts_disabled = |e: &EventRuntime| e.party().travel.skit_prompts_disabled;
    let disable = commands![FieldSystem(21, 0)];
    let mut events = party_runtime(&disable, &[0x20ff]);
    assert_eq!(events.result(), -1);
    events = reload(&events, &[0x20ff], &[0x20ff]);
    assert!(prompts_disabled(&events));
    let enable = commands![FieldSystem(21, 1)];
    events = reload(&events, &enable, &[0x20ff]);
    assert_eq!(events.result(), 0);
    assert!(!prompts_disabled(&events));
    for mode in [1, 0] {
        let handoff = commands![ReturnFieldControl(mode)];
        events = reload(&events, &handoff, &[0x20ff]);
        assert!(events.after(11).player_has_control());
        assert_eq!(prompts_disabled(&events), mode == 1);
    }
}

#[test]
#[ignore = "requires locally cooked party definitions; no devices"]
fn field_countdown_runs_during_pause_and_reentry_preserves_countdown_and_conditions() {
    const CONDITIONS: i32 = 100;
    const KNOCKED_OUT: u32 = 0x8000_0000;
    const PARALYSIS: u32 = 0x80;
    const STATUS: i32 = (KNOCKED_OUT | PARALYSIS) as i32;
    let setup = commands![
        SetFieldCountdown(4),
        SetRingTimer(9),
        ResetFieldTicks(),
        ResetScenarioTicks(),
        SetActorProperty(1, CONDITIONS, STATUS),
        DisableMappedInput(),
        GetFieldCountdown(),
        YieldCommand(0, 2),
        GetFieldCountdown(),
    ];
    let query = commands![GetFieldCountdown()];
    let mut events = party_runtime(&setup, &query);
    assert_eq!(events.result(), 4);
    events.after(2);
    // Scripts read the countdown before the common frame's decrement.
    assert_eq!(events.result(), 3);
    let travel = &events.party().travel;
    assert_eq!((travel.field_ticks, travel.scenario_ticks), (0, 2));
    let read_conditions = commands![EnableMappedInput(), GetActorProperty(1, CONDITIONS)];
    let mut restored = reload(&events, &read_conditions, &query);
    assert_eq!(restored.result(), STATUS);
    assert_eq!(restored.party().travel.scenario_ticks, 2);
    assert_eq!(restored.party().travel.field_countdown, 2);
    assert_eq!(restored.party().travel.ring_timer, 9);
    for _ in 0..3 {
        restored.step().unwrap();
    }
    assert!(restored.trigger(42, true).unwrap());
    restored.step().unwrap();
    assert_eq!(restored.result(), 0);
}

#[test]
fn anchored_followers_stay_centred_across_movement_and_can_be_released() {
    const PLAYER: i32 = 1;
    const FOLLOWER: i32 = 2;
    const BEHAVIOR: i32 = 34;
    let mut world = controlled_world();
    world.controlled_actor = PLAYER;
    // Update the follower first to catch a one-frame lag behind the player.
    world.insert_actor(FOLLOWER, Actor::new(1, [30., -20., 5.]));
    world.insert_actor(PLAYER, Actor::new(1, [0.; 3]));
    let mut events = scene! {
        from world, Default::default();
        main: SetActorProperty(FOLLOWER, BEHAVIOR, i32::from(Behavior::AnchoredToPlayer.code()));
        event: SetActorProperty(FOLLOWER, BEHAVIOR, 0);
    };
    assert_eq!(
        events.after(1).actor(FOLLOWER).autonomy.unwrap().behavior,
        Behavior::AnchoredToPlayer
    );
    assert_eq!(events.actor(FOLLOWER).position, [0.; 3]);

    // Block controls and moving scenery can displace the player before the
    // scheduler starts. Their movement must not accumulate follower separation.
    for position in [[10., 20., 30.], [25., -60., 80.], [4., 2., 1.]] {
        events.actor_mut(PLAYER).position = position;
        assert_eq!(events.after(1).actor(FOLLOWER).position, position);
    }

    let move_player = |events: &mut EventRuntime, destination: [f32; 3]| {
        events
            .step_with_motion(
                0,
                |_| Ok(()),
                |_, _| true,
                |_, id, actor, _| {
                    if id == PLAYER {
                        // This is the final position after collision and grounding.
                        actor.position = destination;
                    }
                },
                |_| Ok(()),
            )
            .unwrap();
    };
    for position in [[8., 0., 2.], [8., 0., 2.], [8., -12., 9.], [-4., -12., -6.]] {
        move_player(&mut events, position);
        assert_eq!(events.actor(FOLLOWER).position, position);
    }

    // A cutscene may move followers separately, then hold their final pose.
    events.world.input_enabled = false;
    events.actor_mut(FOLLOWER).position = [50., 60., 70.];
    assert_eq!(events.after(1).actor(FOLLOWER).position, [50., 60., 70.]);
    events.world.input_enabled = true;
    events.after(1);
    assert_eq!(
        events.actor(FOLLOWER).position,
        events.actor(PLAYER).position
    );

    events.confirm(1);
    let released = events.actor(FOLLOWER).position;
    move_player(&mut events, [100., 200., 300.]);
    assert_eq!(events.actor(FOLLOWER).position, released);
}

#[test]
fn movement_behavior_changes_resume_chasing_and_grab_queries_follow_live_blocks() {
    const FRAGMENT: i32 = 2;
    const BLOCK: i32 = 3101;
    const BEHAVIOR: i32 = 34;
    const GRABBED_BLOCK: i32 = 53;
    // This property always reads the controlled player's block, regardless of target.
    let mut world = controlled_world();
    world.controlled_actor = 1;
    world.insert_actor(1, Actor::new(1, [0., -100., 0.]));
    let mut fragment = Actor::new(1, [100., 0., 0.]);
    fragment.autonomy = Some(Autonomy::new(Behavior::Stationary, 3., fragment.position));
    world.insert_actor(FRAGMENT, fragment);
    let mut block = Actor::new(1, [300., 0., 0.]);
    block.pushable = true;
    world.insert_actor(BLOCK, block);
    world.grabbed_block = Some(BLOCK);
    let mut events = scene! {
        from world, Default::default();
        main: SetActorProperty(FRAGMENT, BEHAVIOR, i32::from(Behavior::ChasePlayer.code()));
        event: GetActorProperty(FRAGMENT, GRABBED_BLOCK);
    };
    // Chasing includes short random idle intervals.
    events.after(60);
    let position = events.actor(FRAGMENT).position;
    assert!(position[0] < 100. && position[1] < 0., "{position:?}");
    assert_eq!(events.confirm(1).result(), BLOCK);
    events.world.actors.remove(&BLOCK);
    assert_eq!(events.confirm(1).result(), 0);
}

#[track_caller]
fn finish_effects(events: &mut EventRuntime) {
    events.after(600);
    for _ in 0..60 {
        events.after(1);
        assert!(
            !events.has_particles()
                && events.world.model_particles.is_empty()
                && events.world.refractions.is_empty(),
            "effect did not stay finished"
        );
    }
}

#[test]
fn fire_keeps_emitting_with_changed_size_after_a_phase_write() {
    let change = commands![
        SetActorProperty(500, 113, 120),
        SetActorProperty(500, 33, 2)
    ];
    let mut events = cast(emitter(0, 0, &[60]), &[], &change);
    events.after(8);
    let largest = events.particles().map(|p| p.size[0]).fold(0., f32::max);
    assert!(largest > 0.);
    assert!(events.trigger(42, true).unwrap());
    let changed = events.tick();
    assert!(
        events
            .after(8)
            .particles()
            .any(|p| p.born > changed && p.size[0] > largest)
    );
}

#[test]
fn travelling_effect_arrives_and_leaves_a_finite_tail() {
    for (kind, color) in [(46, 52), (46, 108), (47, 52), (47, 108), (47, 109)] {
        let resources = bound_model(100, 100, model([], 1));
        let mut world = controlled_world();
        for (index, color) in world.effect_palette.0.iter_mut().enumerate() {
            *color = [index as u8; 4];
        }
        let mut events = scene! {
            from world, resources;
            main: CreateEffectEmitter(
                500, 0, 0, 0, 100, kind, 0, 30, color, 75, 25, -35, 120, 0, 0, 0, 0, 0
            );
            event: DespawnActor(500);
        };
        events.until(30, |e| e.actor(500).position == [120., 0., 0.]);
        assert_eq!(events.actor(500).position, [120., 0., 0.]);
        assert_eq!(events.world.model_particles.is_empty(), kind != 46);
        assert!(events.has_particles());
        for particle in events.particles() {
            if kind == 47 && color == 108 {
                assert!([104, 88, 76, 92, 80, 100, 96].contains(&particle.rgba[0]));
            } else {
                assert_eq!(particle.rgba[0], color as u8);
            }
        }
        assert_eq!(
            events.confirm(1).world.model_particles.is_empty(),
            kind != 46
        );
        finish_effects(&mut events);
    }
}

#[test]
fn stationary_charge_stops_moving_but_keeps_glowing() {
    let charge = emitter(19, 0, &[0, 2, 0, 25, 40, 0, 0]);
    let mut events = cast(charge, &[], &commands![DespawnActor(500)]);
    events.after(20);
    let stopped = events.actor(500).position;
    assert_ne!(stopped, [0.; 3]);
    for _ in 0..20 {
        assert_eq!(events.after(1).actor(500).position, stopped);
        assert!(events.has_particles());
    }
    assert!(events.trigger(42, true).unwrap());
    finish_effects(&mut events);
}

#[test]
fn staged_effects_release_then_expire() {
    for (arguments, release) in [
        (emitter(11, 0, &[0]), 2),
        (emitter(38, 10, &[101, 500, 8, 399, 75]), 2),
        (emitter(23, 0, &[48, 175, 3, 10, 0, 4]), 1),
    ] {
        let release = commands![SetActorProperty(500, 33, release)];
        let mut events = cast(arguments, &[], &release);
        assert!(events.after(2).has_particles());
        assert!(events.confirm(10).has_particles());
        finish_effects(&mut events);
    }
}

#[test]
fn emitter_removal_obeys_the_current_tail_policy() {
    for (initial, changed, survives) in [(0, 1, false), (1, 0, true)] {
        let args = emitter(38, 10, &[101, 500, 8, 300, 75, 0, 0, 0, initial]);
        let remove = commands![SetActorProperty(500, 121, changed), DespawnActor(500)];
        let mut events = cast(args, &[(33, 2)], &remove);
        assert!(events.after(1).has_particles());
        assert_eq!(events.confirm(1).after(2).has_particles(), survives);
        assert_eq!(!events.world.refractions.is_empty(), survives);
        if survives {
            let owned: Vec<_> = events
                .world
                .billboards
                .iter()
                .filter_map(|(&id, particle)| (particle.owner == Some(500)).then_some(id))
                .collect();
            assert!(!owned.is_empty());
            events = scene! {
                from events.world, Default::default();
                main: CreateEffectEmitter(..emitter(16, 0, &[0, 100, 0]));
                event: DespawnActor(500);
            };
            events.confirm(3);
            // Reusing an emitter ID preserves its cleanup group, including older tails.
            assert!(
                owned
                    .iter()
                    .all(|id| !events.world.billboards.contains_key(id))
            );
            assert!(events.world.refractions.is_empty());
        }
        finish_effects(&mut events);
    }
}

#[test]
fn quake_finishes_and_stops_shaking() {
    let quake = emitter(22, 0, &[]);
    let mut events = cast(quake, &[], &commands![GetActorProperty(500, 33)]);
    let mut shook = false;
    for _ in 0..300 {
        events.after(1);
        shook |= events
            .world
            .field_camera
            .as_ref()
            .is_some_and(|c| c.shake.offset != [0.; 2]);
    }
    checkpoints! { events;
        now: shook, events.camera().shake.offset => [0.; 2],
            !events.has_particles() && events.world.refractions.is_empty();
        confirm(1): events.result() => 3;
    }

    let mut events = cast(quake, &[], &commands![DespawnActor(500)]);
    assert_ne!(events.after(50).camera().shake.offset, [0.; 2]);
    assert!(!events.confirm(10).has_actor(500));
    assert_eq!(events.camera().shake.offset, [0.; 2]);
}

#[test]
fn actor_exit_wait_removes_the_departing_actor_after_motion() {
    for wait in [4, 6] {
        for distance in [0, 100] {
            let mut world = controlled_world();
            world.insert_actor(80, Actor::new(1, [0.; 3]));
            let mut events = scene! {
                from world, Default::default();
                main: MoveActor(80, distance, 0, 0, 20), YieldCommand(wait, 80), SetEventBit(42);
            };
            if distance > 0 {
                assert!(events.after(1).has_actor(80));
                assert!(!events.flag(42));
            }
            assert!(events.after(10).flag(42));
            assert_eq!(events.has_actor(80), wait == 4);
        }
    }
}

#[test]
fn controlled_actor_wait_finishes_the_vertical_motion_before_resuming() {
    for wait in [4, 6] {
        let mut world = GameWorld::default();
        world.controlled_actor = 7;
        let mut actor = Actor::new(7, [0.; 3]);
        actor.grounded = false;
        world.insert_actor(7, actor);
        let mut events = scene! {
            from world, Default::default();
            main: MoveActor(CONTROLLED_ACTOR, 0, 0, -100, 20),
                YieldCommand(wait, CONTROLLED_ACTOR),
                SetEventBit(42);
        };
        for _ in 0..6 {
            assert!(!events.after(1).flag(42));
        }
        assert!(events.after(1).flag(42));
        assert_eq!(events.actor(7).position, [0., 0., -100.]);
    }
}

#[test]
fn rheaird_crash_debris_moves_without_spinning_and_expires() {
    for kind in 52..=54 {
        let mut events = scene! {
            main: CreateEffectObject(
                kind, 162, 4618, -950, 158, 50, -2, 100, 261, 25, 255, 0, 33, 0
            );
        };
        let debris = events.particle(1).clone();
        assert_eq!(events.after(1).particle(1).position, debris.position);
        events.after(1);
        let moved = events.particle(1);
        assert!(moved.position[0] > debris.position[0]);
        assert!(moved.position[1] < debris.position[1]);
        assert!(moved.position[2] > debris.position[2]);
        let distance = moved
            .position
            .iter()
            .zip(debris.position)
            .map(|(next, start)| (next - start).powi(2))
            .sum::<f32>()
            .sqrt();
        assert!((distance - 2.).abs() < 0.001);
        assert_eq!(moved.rotation, [0.; 3]);
        assert_eq!(debris.alpha(debris.born), 255.);
        assert!(debris.alpha(debris.born + 162) < 255.);
        for _ in 2..164 {
            events.after(1);
        }
        assert!(!events.has_particles());
    }
}

#[test]
fn scattering_particles_preserve_dark_blending_and_release_expanding_rings() {
    use resonance_events::effect::Blend;
    for phase in 0..=2 {
        for override_blend in [false, true] {
            let args = emitter(13, 8, &[32, 25, 25, 10, 15, 600, 150]);
            let properties = [(33, phase), (45, 0)];
            let count = if override_blend { 2 } else { 1 };
            let mut events = cast(args, &properties[..count], &[0x20ff]);
            for (index, color) in events.world.effect_palette.0.iter_mut().enumerate() {
                *color = [index as u8; 4];
            }
            events.after(3);
            let mut counts = [0; 2];
            for particle in events.particles() {
                let glow = particle.recipe == resonance_content::effect::sprite::GLOW_SPRITE;
                counts[usize::from(glow)] += 1;
                let expected = match (glow, override_blend) {
                    (true, true) => Some(Blend::Alpha),
                    (true, false) => Some(Blend::Additive),
                    (false, true) => Some(Blend::Subtractive),
                    (false, false) => None,
                };
                assert_eq!(particle.blend, expected);
                if glow {
                    assert_eq!(&particle.rgba[..3], &[32; 3]);
                    assert_eq!(particle.rgba[3], if phase == 2 { 50 } else { 125 });
                } else if override_blend {
                    if phase == 0 {
                        assert!([104, 88, 76, 92, 80, 100, 96].contains(&particle.rgba[0]));
                    } else {
                        assert_eq!(&particle.rgba[..3], &[36; 3]);
                    }
                } else {
                    assert!([32, 39, 46, 53].contains(&particle.rgba[0]));
                }
                if phase == 2 && glow {
                    let radius = particle.position[0].hypot(particle.position[2]);
                    assert!((radius - (1 + events.tick() - particle.born) as f32).abs() < 0.001);
                    assert_eq!(particle.position[1], 0.);
                    assert_eq!(particle.size_delta, 0.25);
                }
            }
            assert_eq!(counts, [1, if phase == 2 { 5 } else { 3 }]);
        }
    }
}

#[test]
fn particles_inherit_scripted_appearance_from_their_emitter() {
    use resonance_events::effect::Blend;
    for (kind, parameters, count) in [
        (9, vec![1, 60, 60, 1, 90, 13, 25, 20, 4, 0], 4),
        (14, vec![32, 40, 0, 0, 0, 0, 0, 0, 0, 0], 7),
        (14, vec![32, 40, 0, 0, 0, 0, 0, 0, 0, 1], 7),
        (34, vec![32, 210, 5, 4, 1, 75, 100], 5),
    ] {
        for scripted_appearance in [false, true] {
            let args = emitter(kind, 100, &parameters);
            let appearance: &[(i32, i32)] = if scripted_appearance {
                &[(45, 2), (8, 91), (42, 17)]
            } else {
                &[]
            };
            let mut events = cast(args, appearance, &[0x20ff]);
            assert_eq!(events.after(1).world.billboards.len(), count);
            let expected = if scripted_appearance {
                Some(Blend::Subtractive)
            } else if kind == 14 && parameters[9] == 1 {
                Some(Blend::Alpha)
            } else {
                None
            };
            for particle in events.particles() {
                assert_eq!(particle.blend, expected);
                if scripted_appearance {
                    assert_eq!(particle.rgba[0], 17);
                    assert_eq!(particle.rgba[3], 91);
                }
                if kind == 34 {
                    assert_eq!(
                        particle.alpha(particle.born + 30),
                        f32::from(particle.rgba[3]) - 30.
                    );
                }
            }
        }
    }
}

#[test]
fn released_emitters_leave_finite_tails_after_despawning() {
    for arguments in [
        emitter(13, 8, &[35, 35, 25, 10, 25, 600, 180]),
        emitter(15, 100, &[33, 30, 20, 1, 0, 1, 0, 0, 1, 0]),
        emitter(49, 0, &[73, 50, 5, 50, 25]),
    ] {
        let release = commands![
            SetActorProperty(500, 33, 1),
            YieldCommand(0, 30),
            DespawnActor(500)
        ];
        let mut events = cast(arguments, &[], &release);
        assert!(events.after(30).has_particles());
        events.confirm(1);
        assert!(!events.after(32).has_actor(500));
        assert!(events.has_particles());
        finish_effects(&mut events);
    }
}

#[test]
fn converging_effects_approach_the_center_and_expire() {
    for (args, recipe) in [
        (emitter(38, 10, &[101, 500, 8, 300, 75]), None),
        (
            emitter(27, 0, &[33, 1500, -30, 1000, 150]),
            Some(resonance_content::effect::sprite::STREAK_SPRITE),
        ),
    ] {
        let mut events = cast(args, &[], &[0x20ff]);
        events.after(1);
        let (&id, particle) = events
            .world
            .billboards
            .iter()
            .find(|(_, p)| recipe.is_none_or(|r| p.recipe == r))
            .unwrap();
        let distance = |p: [f32; 3]| p.iter().map(|v| v * v).sum::<f32>();
        let start = distance(particle.position);
        events.after(20);
        assert!(distance(events.particle(id).position) < start);
        finish_effects(&mut events);
    }
}

#[test]
fn crystal_sparks_spread_during_travel_and_scatter_faster_on_release() {
    // HOL_D03's crystal handoff: palette, glow, spark size, lifetime, speed.
    let mut events = scene! {
        from controlled_world(), Default::default();
        main: CreateEffectEmitter(..emitter(49, 0, &[73, 50, 5, 50, 25])),
            MoveActor(500, 200, 0, 0, 2);
        event: SetActorProperty(500, 33, 1), YieldCommand(0, 20), DespawnActor(500);
    };
    events.after(5);
    let (&id, spark) = events
        .world
        .billboards
        .iter()
        .find(|(_, p)| p.recipe == 7 && p.lifetime == 51)
        .unwrap();
    let position = spark.position;
    let center = events.actor(500).position;
    let distance = |a: [f32; 3], b: [f32; 3]| {
        a.into_iter()
            .zip(b)
            .map(|(a, b)| (a - b).powi(2))
            .sum::<f32>()
            .sqrt()
    };
    events.after(10);
    assert!((distance(events.particle(id).position, position) - 2.5).abs() < 0.001);
    assert!(distance(events.actor(500).position, center) > 10.);

    events.confirm(2);
    let born = events
        .particles()
        .filter(|p| matches!(p.recipe, 7 | 69))
        .map(|p| p.born)
        .max()
        .unwrap();
    let burst: Vec<_> = events
        .world
        .billboards
        .iter()
        .filter(|(_, p)| p.born == born && matches!(p.recipe, 7 | 69))
        .map(|(&id, p)| (id, p.position))
        .collect();
    assert_eq!(burst.len(), 250);
    events.after(10);
    for (id, position) in burst {
        assert!((distance(events.particle(id).position, position) - 25.).abs() < 0.001);
    }
    finish_effects(&mut events);
}

#[test]
fn seal_blessing_descends_then_releases_an_expanding_sphere() {
    let mut args = emitter(31, -2, &[35, 20, 300, 1, 1, 50, 50, 255, -15, 20]);
    args[1..4].copy_from_slice(&[200, 300, 100]);
    let mut events = cast(args, &[], &commands![SetActorProperty(500, 33, 2)]);
    events.after(30);
    let center = events.actor(500).position;
    assert!(center[2] < 100.);
    assert!(!events.has_particles());
    events.trigger(42, true).unwrap();
    checkpoints! { events;
        after(5): events.particles().all(|p| p.position == center && p.size[0] > 0.),
            events.has_particles();
        after(30): !events.has_particles();
    }
}

#[test]
fn attached_trails_track_the_camera_without_following_a_replacement_emitter() {
    let mut events = scene! {
        from controlled_world(), Default::default();
        main: CreateEffectEmitter(..emitter(55, 0, &[98, 15, 15, 0, 50, 0, 25, 5]));
        event: DespawnActor(500),
            CreateEffectEmitter(..emitter(55, 0, &[98, 60, 15, 0, 50, 0, 25, 5]));
    };
    events.world.field_camera = Some(emitter_camera());
    while !events.has_particles() {
        assert!(events.after(1).tick() < 60, "aura did not emit");
    }
    for eye in [[100., 0., 50.], [0., 100., 50.]] {
        events.world.field_camera.as_mut().unwrap().cameras[0].position = eye;
        events.after(1);
        let expected = [-eye[0] / 100. * 15., -eye[1] / 100. * 15., 0.];
        assert!(events.particles().all(|p| p.position == expected));
    }
    let tails: Vec<_> = events.world.billboards.keys().copied().collect();
    events.confirm(2);
    for id in tails {
        assert_eq!(events.particle(id).position, [0., -15., 0.]);
    }
}

#[test]
fn aura_offset_changes_only_new_glows() {
    let change = commands![SetActorProperty(500, 114, 60)];
    let mut events = cast(emitter(28, 0, &[33, 15]), &[], &change);
    let mut camera = emitter_camera();
    camera.cameras[0].position = [100., 0., 50.];
    events.world.field_camera = Some(camera);
    events.after(2);
    let (&id, glow) = events
        .world
        .billboards
        .iter()
        .max_by_key(|(_, p)| p.born)
        .unwrap();
    assert_eq!(glow.position, [-15., 0., 0.]);
    assert_eq!(events.confirm(2).particle(id).position, [-15., 0., 0.]);
    assert!(events.particles().any(|p| p.position == [-60., 0., 0.]));
    events.world.field_camera.as_mut().unwrap().cameras[0].position = [0., 100., 50.];
    assert_eq!(events.after(1).particle(id).position, [0., -15., 0.]);
}

#[test]
fn falling_particles_show_their_birth_pose_and_preserve_a_scripted_rotation() {
    let change = commands![SetEffectProperty(1, 143, 0)];
    let resources = || ResourceLibrary {
        particles: [(
            25,
            ParticleKind::Flutter(resonance_content::effect::FlutterRecipe {
                texture: "leaf.png".into(),
                uv: [0., 0., 1., 1.],
                aspect_ratio: 1.,
                palette: vec![[64, 64, 64, 255]],
                fall_speed: 2.,
                fall_variation: 0.,
                spin: 0.2,
            }),
        )]
        .into(),
        ..Default::default()
    };
    for (call, args) in [
        (
            Call::CreateEffectObject,
            &[43, 60, 0, 0, 100, 0, 0, 0, 0, 20, 255, 0, 0, 0][..],
        ),
        (
            Call::CreateParticle,
            &[25, 60, 0, 0, 100, 0, 0, 0, 20, 255, 0, 0, 0][..],
        ),
    ] {
        let setup = script(&[(call, args)]);
        let mut events = runtime(program(&setup, &change), resources(), controlled_world());
        let seed = events.world.random_state;
        // A newly created leaf must not consume randomness ahead of this update's emitters.
        assert_eq!(events.particle(1).rotation, [0.; 3]);
        events.confirm(1);
        let particle = events.particle(1);
        assert_eq!(particle.position, [0., 0., 100.]);
        assert_ne!(particle.rotation[2], 0.);
        assert_ne!(events.world.random_state, seed);
        checkpoints! { events;
            after(1): events.particle(1).rotation[2] => 0., events.particle(1).position[2] < 100.;
            after(1): events.particle(1).rotation[2] => 0.2;
        }
    }
}

#[test]
fn changing_a_fading_particles_opacity_resumes_from_the_new_value() {
    scene! {
        from controlled_world(), Default::default();
        main: CreateEffectObject(0, 90, 0, 0, 0, 0, 0, 0, 0, 10, 255, 0, 0, 0);
        event: SetEffectProperty(1, 128, 200);
        check e;
        after(70): e.particle(1).alpha(e.tick()) < 200.;
        confirm(2): e.particle(1).alpha(e.tick()) => 200.;
        after(1): e.particle(1).alpha(e.tick()) => 192.;
    }
}

#[test]
fn particle_fade_decreases_until_the_particle_expires() {
    let mut events = scene! {
        main: CreateEffectObject(0, 6, 0, 0, 0, 0, 0, 0, 0, 10, 20, 0, 0, 0),
            SetEffectProperty(1, 146, 8);
    };
    let lifetime = events.particle(1).lifetime;
    let mut previous = 20.;
    for _ in 0..lifetime + 1 {
        events.after(1);
        if let Some(particle) = events.world.billboards.get(&1) {
            let alpha = particle.alpha(events.tick());
            assert!((0. ..=previous).contains(&alpha));
            previous = alpha;
        }
    }
    assert!(previous < 20.);
    assert!(!events.has_particles());
}

#[test]
fn atan2_consumes_both_coordinates_and_preserves_signed_quadrants() {
    for (y, x, expected) in [
        (0, 0, 0),
        (1, 0, 90),
        (0, -1, 180),
        (-3, -2, -123),
        (3, 2, 56),
    ] {
        let events = scene! { main: Atan2Degrees(y, x); };
        assert_eq!(events.result(), expected);
    }
}

#[test]
fn actor_heading_queries_handle_coincident_points_and_cardinal_directions() {
    for (second, position, expected) in [
        (1, [0., 0., 0.], 0),
        (2, [0., 0., 0.], 0),
        (2, [0., 0., 100.], 0),
        (2, [0., -10., 0.], 0),
        (2, [10., 0., 0.], 90),
        (2, [0., 10., 0.], 180),
        (2, [-10., 0., 0.], 270),
    ] {
        let mut world = raw_actor_world(1, Actor::new(1, [0.; 3]));
        world.actors.insert(2, Actor::new(1, position));
        let events = scene! {
            from world, Default::default();
            main: MeasureActorGeometry(0, 1, second);
        };
        assert_eq!(events.result(), expected);
    }
}

#[test]
fn actor_geometry_resolves_attachments_without_changing_script_coordinates() {
    let resources = model_resources(1, skeletal_model(&[("root", None, [0.; 3])]));
    let mut world = raw_actor_world(1, Actor::empty([0.; 3]));
    world.actors.insert(10, Actor::new(1, [300., 0., 400.]));
    let mut attached = Actor::empty([0.; 3]);
    attached.attachment = Some(Attachment {
        actor: 10,
        bone: "root".into(),
    });
    world.actors.insert(2, attached);
    world.controlled_actor = 2;
    let queries: &[(Call, &[i32], i32)] = &[
        (Call::MeasureActorGeometry, &[0, 1, CONTROLLED_ACTOR], 90),
        (Call::MeasureActorGeometry, &[1, 1, CONTROLLED_ACTOR], 300),
        (Call::MeasureActorGeometry, &[2, 1, CONTROLLED_ACTOR], 400),
        (Call::MeasureActorGeometry, &[3, 1, CONTROLLED_ACTOR], 500),
        (Call::GetActorProperty, &[CONTROLLED_ACTOR, 1], 0),
        (Call::GetActorProperty, &[CONTROLLED_ACTOR, 2], 0),
        (Call::GetActorProperty, &[CONTROLLED_ACTOR, 3], 0),
    ];
    let mut code = Vec::new();
    for (index, &(call, args, _)) in queries.iter().enumerate() {
        code.extend([0x1200, 0x100 + index as u16 * 4]);
        native(&mut code, call, args);
        code.extend([0x3010, 0x3000]);
    }
    code.push(0x20ff);
    let events = run_main(&code, resources, world);
    assert_results(queries, |address| events.scalar(address));
}

#[test]
fn scaled_square_root_preserves_the_native_units_and_signed_domain() {
    for (sample, expected) in [(2250, 1500), (250_000, 15_811), (0, 0), (-1000, -1000)] {
        let events = scene! { main: ScaledSquareRoot(sample); };
        assert_eq!(events.result(), expected);
    }
}

#[test]
fn feedback_expires_on_the_simulation_clock_and_stops_on_scene_cancel() {
    let mut events = scene! { main: ShakeCamera(10, 0, 2), RumbleController(0, 2, 1); };
    for (updates, remaining) in [(0, 2), (1, 1), (1, 0)] {
        let rumble = events.after(updates).world.rumble.unwrap();
        assert_eq!(
            rumble.remaining(events.tick()),
            Some(remaining),
            "tick {}",
            events.tick()
        );
    }
    assert_eq!(events.after(1).camera().shake.offset, [0.; 2]);
    events.world.rumble = Some(rumble::Rumble::new(0, -1, true, events.tick()).unwrap());
    events.cancel();
    assert!(events.world.rumble.is_none());
}

#[test]
fn bone_scale_tweens_from_bind_pose_and_survives_other_controller_commands() {
    const ACTOR: i32 = 1;
    const MODEL: u32 = 9;
    let mut world = actor_world(ACTOR, MODEL);
    world.controlled_actor = ACTOR;
    let events = scene! {
        from world, model_resources(MODEL, named_model(["Seal"]));
        main: ConfigureActorBoneScale(CONTROLLED_ACTOR, 2, 0, 0, 100, 200, 4),
            ConfigureActorBoneTranslation(ACTOR, 2, 0, 0, 50, 0, 1),
            ConfigureActorAttachment(ACTOR, 2, 0, 0, 0, 90, 1);
    };
    let adjustment = &events.actor(ACTOR).appearance.bone_adjustments[&2];
    let scale = adjustment.scale.as_ref().unwrap();
    let bind = [2., 3., 4.];
    assert_eq!(scale.sample(1, bind), [1., 2., 3.]);
    assert_eq!(adjustment.translation(1), [0., 50., 0.]);
    let interrupted = BoneScale::new(Some(scale), [0.; 3], 2, 1);
    assert_eq!(interrupted.sample(1, bind), [0.5, 1., 1.5]);
    assert_eq!(interrupted.sample(2, bind), [0.; 3]);
    assert_eq!(scale.sample(3, bind), [0., 1., 2.]);
}

#[test]
fn field_bone_tweens_take_their_first_step_on_the_next_model_update() {
    let mut world = field_world();
    world.insert_actor(5, Actor::new(5, [0.; 3]));
    let mut resources = blinking_models(&[5]);
    resources.models.get_mut(&5).unwrap().names = vec!["neck".into(), "head".into()];
    resources.blink.as_mut().unwrap().frames = vec![1, 2];
    let mut events = scene! {
        from world, resources;
        main: YieldCommand(0, 1),
            ConfigureActorHeadNeck(5, 0, 1, 160, 0, 0, 4),
            ConfigureActorBoneTranslation(5, 1, 1, 80, 0, 0, 4),
            ConfigureActorBoneScale(5, 1, 1, 600, 100, 100, 4), YieldCommand(0, 1),
            ConfigureActorAttachment(5, 1, 1, 60, 0, 0, 2),
            ConfigureActorAttachment(5, 1, 1, 0, 0, 0, 2),
            ConfigureActorBoneTranslation(5, 1, 1, 0, 0, 0, 2),
            ConfigureActorBoneScale(5, 1, 1, 100, 100, 100, 2);
    };
    events.after(1);
    let model = events.world.field_model_actor(5).unwrap();
    assert!(model.appearance.bone_adjustments.is_empty());
    assert_eq!(
        events.eye_frame(model).unwrap(),
        events.actor(5).appearance.eyes.unwrap().frame,
        "turning the head must keep the current blink frame"
    );
    for (neck, head, scale) in [(20., 20., 3.), (40., 10., 2.), (60., 0., 1.), (80., 0., 1.)] {
        events.after(1);
        let actor = events.world.field_model_actor(5).unwrap();
        let pose = &actor.appearance.bone_adjustments;
        let tick = events.tick();
        assert_eq!(pose[&0].sample(tick)[0], neck);
        assert_eq!(pose[&1].sample(tick)[0], head);
        assert_eq!(pose[&1].translation(tick)[0], head);
        assert_eq!(
            pose[&1].scale.as_ref().unwrap().sample(tick, [2.; 3])[0],
            scale
        );
    }
}

#[test]
fn bound_particles_move_grow_fade_and_expire() {
    const RECIPE: i32 = 10;
    const GROWTH: i32 = 135;
    {
        let resources = ResourceLibrary {
            particles: [(RECIPE, ParticleKind::Glow)].into(),
            ..Default::default()
        };
        let mut events = scene! {
            from GameWorld::default(), resources;
            main: CreateParticle(RECIPE, 4, 0, 0, 10, 1, 0, 0, 20, 100, -10, 0, 0),
                SetEffectProperty(1, GROWTH, 200);
        };
        assert_eq!(events.world.billboards.len(), 1);
        events.after(2);
        let particle = events.particle(1);
        checkpoints! { events;
            now: particle.position => [2., 0., 10.], particle.size => [24.; 2],
                particle.alpha(events.tick()) => 80.;
            after(3): !events.has_particles();
        }
    }
}

#[test]
fn sprite_constructors_share_animation_and_preserve_their_motion_units() {
    use resonance_content::effect::sprite::{
        BURST_SPRITE, COOKING_CLOUDS, FLAME_PLUME_SPRITE, FLAME_SPRITE, GLOW_SPRITE,
        LIGHTNING_BOLT_SPRITE, SMOKE_SPRITE, SPARKLE_CLUSTER_SPRITE, SQUARE_GLOW_SPRITE,
        STATION_GLOW_SPRITE, STATION_HALO_SPRITE, SWIRL_SPRITE,
    };
    for kind in [
        GLOW_SPRITE,
        SMOKE_SPRITE,
        STATION_GLOW_SPRITE,
        FLAME_SPRITE,
        STATION_HALO_SPRITE,
        BURST_SPRITE,
        SWIRL_SPRITE,
        SPARKLE_CLUSTER_SPRITE,
        SQUARE_GLOW_SPRITE,
        LIGHTNING_BOLT_SPRITE,
        FLAME_PLUME_SPRITE,
    ]
    .into_iter()
    .chain(COOKING_CLOUDS)
    {
        let recipe = i32::from(kind);
        let mut events = scene! {
            main: CreateParticle(recipe, 100, 0, 0, 0, 3, 4, 0, 20, 200, -1, 0, 0),
                CreateEffectObject(recipe, 100, 0, 0, 0, 30, 40, 0, 500, 20, 200, -1, 0, 0);
        };
        events.after(6);
        let a = events.particle(1);
        let b = events.particle(2);
        checkpoints! { events;
            now: a.recipe => if COOKING_CLOUDS.contains(&kind) { GLOW_SPRITE } else { kind },
                a.position => [15., 20., 0.], a.position => b.position, a.rotation => b.rotation,
                a.alpha(events.tick()) => b.alpha(events.tick());
            after(96): !events.has_particles();
        }
    }
}

#[test]
fn changing_particle_velocity_preserves_position_until_the_next_motion_update() {
    scene! {
        from controlled_world(), Default::default();
        main: CreateParticle(0, 100, 0, 0, 0, 0, 0, 0, 20, 200, -1, 0, 0),
            SetEffectProperty(1, 129, 50),
            SetEffectProperty(1, 131, -150);
        event: SetEffectProperty(1, 138, 2);
        check e;
        after(3): e.particle(1).position => [1., 0., -3.];
        confirm(2): e.particle(1).position => [2., 0., -6.];
        after(1): e.particle(1).position => [4., 0., -7.5];
    }
}

#[test]
fn directed_particles_retain_direction_while_stopped_and_can_resume_at_fractional_speed() {
    for kind in [0, 27] {
        let mut events = scene! {
            from controlled_world(), Default::default();
            main: CreateEffectObject(kind, 100, 0, 0, 0, 10, 0, 0, 99, 20, 255, 0, 0, 0);
            event: SetEffectProperty(1, 136, 50);
        };
        let position = |world: &GameWorld| match kind {
            0 => world.billboards[&1].position,
            _ => world.refractions[&1].position,
        };
        checkpoints! { events;
            after(3): position(&events.world) => [0.; 3];
            confirm(2): position(&events.world) => [0.; 3];
            after(1): position(&events.world) => [0.5, 0., 0.];
        }
    }
}

#[test]
fn explicit_particle_tints_can_replace_palette_channels_with_neutral() {
    for channel in 0..3 {
        let mut world = controlled_world();
        let mut expected = [10, 20, 30, 255];
        world.effect_palette.0[0] = expected;
        let mut events = scene! {
            from world, ResourceLibrary::default();
            main: CreateEffectObject(10, 30, 0, 0, 0, 0, 0, 0, 0, 20, 255, 0, 0, 0);
            event: SetEffectProperty(1, 125 + channel as i32, 64);
        };
        assert_eq!(events.after(3).confirm(1).particle(1).rgba, expected);
        events.after(1);
        expected[channel] = 64;
        assert_eq!(events.particle(1).rgba, expected);
    }
}

#[test]
fn ripple_tint_and_growth_apply_after_the_current_motion_update() {
    let mut events = scene! {
        from controlled_world(), Default::default();
        main: CreateEffectObject(27, 40, 0, 0, 0, 1, 0, 0, 100, 100, 255, 0, 0, 0);
        event: SetEffectProperty(1, 135, 200),
            SetEffectProperty(1, 125, 225),
            SetEffectProperty(1, 126, 225),
            SetEffectProperty(1, 127, 100);
    };
    events.after(10);
    let size = events.world.refractions[&1].size;
    assert_eq!(events.confirm(1).world.refractions[&1].size, size);
    assert_eq!(events.world.refractions[&1].tint, [None; 3]);
    assert_eq!(events.after(1).world.refractions[&1].size, size);
    assert_eq!(events.world.refractions[&1].tint, [225, 225, 100].map(Some));
    assert_eq!(events.after(1).world.refractions[&1].size, size + 2.);
}

#[test]
fn model_particles_animate_and_expire_without_aliasing_actor_handles() {
    const MODEL: i32 = 9;
    const PERMANENT: i32 = i16::MAX as i32;
    const ANGULAR_Z: i32 = 431;
    const SCALE_X: i32 = 432;
    const VELOCITY_X: i32 = 423;
    let setup = commands![
        CreateModelParticle(MODEL, PERMANENT, 0, 0, 0, 0, 0, 0, 100, 255, 0),
        SetModelParticleProperty(1, ANGULAR_Z, 40),
        SetModelParticleProperty(1, SCALE_X, 150),
        SetModelParticleProperty(1, 438, 300),
        // Red is a byte.
        CreateModelParticle(MODEL, 2, 0, 0, 0, 0, 0, 0, 100, 255, -10),
        SetModelParticleProperty(2, VELOCITY_X, 100),
        SetModelParticleProperty(2, 448, 2),
        // Linear fade.
    ];
    let mut world = controlled_world();
    world.insert_actor(1, Actor::new(MODEL as u32, [99.; 3]));
    let resources = ResourceLibrary {
        bindings: [(MODEL, (ResourceKind::Model, MODEL as u32))].into(),
        ..Default::default()
    };
    let reverse = commands![SetModelParticleProperty(1, ANGULAR_Z, -40)];
    let mut events = runtime(program(&setup, &reverse), resources, world);
    checkpoints! { events;
        after(1): events.world.model_particles[&1].rgba[0] => 44,
            events.world.model_particles[&2].position => [0.; 3],
            events.world.model_particles[&2].rgba[3] => 255;
        after(1): events.world.model_particles[&2].position => [1., 0., 0.];
        after(1): events.world.model_particles[&2].position => [2., 0., 0.],
            events.world.model_particles[&2].rgba[3] => 255 - 2 * 10;
        after(1): !events.world.model_particles.contains_key(&2);
    }
    let permanent = &events.world.model_particles[&1];
    assert!((permanent.rotation[2] - 0.4 * (events.tick() - 1) as f32).abs() < 0.0001);
    assert_eq!(permanent.scale, [1.5, 1., 1.]);
    assert_eq!(events.actor(1).position, [99.; 3]);

    let before = permanent.rotation[2];
    checkpoints! { events;
        confirm(2): (events.world.model_particles[&1].rotation[2] - before - 0.8).abs() < 0.0001;
        after(1): (events.world.model_particles[&1].rotation[2] - before - 0.4).abs() < 0.0001;
    }
}

/// Check cue identity in playback order, returning volume, pan, slot and repeat.
#[track_caller]
fn sound_at(events: &EventRuntime, index: usize, id: u32) -> (u8, u8, Option<u8>, bool) {
    let AudioCommand::Named(NamedAudioCommand::Sound {
        sound,
        volume,
        pan,
        slot,
        repeat,
    }) = &events.audio()[index]
    else {
        panic!("expected cue {id} at {index}, got {:?}", events.audio());
    };
    let library = events.resources().library.as_ref().unwrap();
    assert_eq!(
        *sound,
        library.native_key(id).unwrap(),
        "cue {id} at {index}"
    );
    (*volume, *pan, *slot, *repeat)
}

#[test]
fn controlled_actor_ambient_sound_starts_and_stops_on_the_current_leader() {
    let mut world = controlled_world();
    world.controlled_actor = 5;
    world.insert_actor(5, Actor::new(5, [0.; 3]));
    let mut events = scene! {
        from world, scene_resources();
        main: SetActorAmbientSound(CONTROLLED_ACTOR, 181, 200, 800);
        event: SetActorAmbientSound(CONTROLLED_ACTOR, -1, 0, 0);
    };
    assert_eq!(events.after(2).audio().len(), 1);
    assert!(matches!(sound_at(&events, 0, 181), (72, _, Some(5), true)));
    events.world.audio_commands.clear();
    assert!(events.confirm(2).actor(5).ambient_sound.is_none());
    assert!(matches!(events.audio(), [AudioCommand::StopSound(5)]));
}

#[test]
fn actor_sounds_attenuate_pan_and_ignore_removed_emitters() {
    let resources = scene_resources();
    let mut world = GameWorld::default();
    world.controlled_actor = 1;
    for (id, x) in [(1, 0.), (10, -500.), (11, 250.), (12, 2000.)] {
        world.insert_actor(id, Actor::new(1, [x, 0., 0.]));
    }
    let mut camera = camera::CameraRig::default();
    camera.position = [0., -1000., 0.];
    camera.target = [0.; 3];
    world.field_camera = Some(camera);
    let events = scene! {
        from world, resources;
        main: PlayActorSound(10, 154, 200, 1000),
            PlayActorSound(11, 154, 200, 1000),
            PlayActorSound(12, 154, 100, 1000),
            PlayActorSound(999, 154, 100, 1000);
    };
    assert_eq!(events.audio().len(), 3);
    for (index, expected, range) in [(0, 100, 0..=63), (1, 22, 65..=127)] {
        let (volume, pan, slot, repeat) = sound_at(&events, index, 154);
        assert_eq!(
            (volume, slot, repeat),
            (expected, None, false),
            "actor sound {index}"
        );
        assert!(range.contains(&pan), "actor sound {index}: {pan}");
    }
    assert_eq!(sound_at(&events, 2, 154).0, 0);
}

#[test]
fn sewer_actor_sound_sentinel_preserves_the_preceding_cue() {
    let resources = scene_resources();
    // SEW_D00's background event plays cue 318, then immediately issues
    // PlayActorSound(actor, -1, 0, 0). Actor audio uses an unbound voice:
    // the sentinel neither starts a sound nor releases the preceding cue.
    for sentinel in [-1, 0xffff] {
        let mut world = GameWorld::default();
        world.controlled_actor = 1;
        world.insert_actor(1, Actor::new(1, [0.; 3]));
        world.insert_actor(10, Actor::new(1, [0.; 3]));
        let events = scene! {
            from world, resources.clone();
            main: PlayActorSound(10, 318, 127, 2000), PlayActorSound(10, sentinel, 0, 0);
        };
        assert_eq!(events.audio().len(), 1, "sentinel {sentinel}");
        assert_eq!(sound_at(&events, 0, 318), (127, 64, None, false));
    }
}

#[test]
fn sound_slot_controls_ignore_unknown_operations_and_continue() {
    let events = scene! {
        from Default::default(), scene_resources();
        main: ConfigureSound(1, 255, 102),
            ConfigureSound(1, 100, 90),
            ConfigureSound(1, 101, -60),
            ConfigureSound(1, 102, 255),
            ConfigureSound(2, -1, 0),
            PlaySoundSimple(164, 0);
    };
    assert!(matches!(
        events.audio(),
        [
            AudioCommand::SoundVolume {
                slot: 1,
                volume: 90
            },
            AudioCommand::SoundPan { slot: 1, pan: 34 },
            AudioCommand::StopSound(1),
            _,
        ]
    ));
    sound_at(&events, 3, 164);
    assert_eq!(events.active_instances(), 0);
}

#[test]
fn scripted_sound_volume_uses_the_low_seven_bits() {
    // These are authored volumes in Dirk's house, Izoold and Toize Mine.
    let events = scene! {
        from Default::default(), scene_resources();
        main: PlaySound(390, 0, -80, 255),
            PlaySound(132, 0, 200, 255),
            ConfigureSound(1, 100, -80),
            ConfigureSound(1, 100, 200);
    };
    assert_eq!(events.audio().len(), 4);
    for (index, cue, expected) in [(0, 390, 48), (1, 132, 72)] {
        let (volume, _, _, repeat) = sound_at(&events, index, cue);
        assert_eq!((volume, repeat), (expected, false), "cue {cue}");
        let command = &events.audio()[index + 2];
        assert!(
            matches!(command, AudioCommand::SoundVolume { slot: 1, volume } if *volume == expected),
            "cue {cue} volume control: {command:?}"
        );
    }
}

#[test]
fn scripted_sound_minus_one_releases_only_an_explicit_slot() {
    let events = scene! {
        from Default::default(), scene_resources();
        main: PlaySound(164, 0, 255, 0),
            PlaySound(-1, 0, 255, 0),
            PlaySound(-1, 0, 0, 4),
            PlaySound(-1, 0, 255, 255),
            PlaySoundSimple(-1, 0);
    };
    assert_eq!(
        events.audio().len(),
        3,
        "unbound -1 requests are consumed as no-ops"
    );
    assert_eq!(sound_at(&events, 0, 164).2, Some(0));
    assert!(matches!(events.audio()[1], AudioCommand::StopSound(0)));
    assert!(matches!(events.audio()[2], AudioCommand::StopSound(4)));
    assert!(events.main_finished());
}

#[test]
#[ignore = "requires locally cooked party definitions; no devices"]
fn field_system_leader_commands_read_and_change_the_party_selection() {
    let (mut world, resources) = cooked_party();
    let library = resources.library.as_ref().unwrap();
    world.party.as_mut().unwrap().field_leader = Some(library.native_key(3).unwrap());
    world.controlled_actor = 1000;
    for (command, expected, leader) in [(13, 3, 3), (14, 3, 2), (13, 2, 2)] {
        let events = scene! { from world, resources.clone(); main: FieldSystem(command, 2); };
        let owner = character_key(library, expected);
        checkpoints! { events;
            now: events.value(0x20) => ResourceLibrary::asset(&owner),
                events.party().field_leader => Some(library.native_key(leader).unwrap()),
                events.world.controlled_actor => 1000;
        }
        world = events.world;
    }
}

#[test]
fn inactive_ambient_modes_still_accept_scripted_movement() {
    for (spawn, behavior, speed) in [
        (Call::SpawnActor, 13, 8),
        (Call::SpawnActor, 300, 0),
        (Call::CreateSceneActor, 90, 0),
        (Call::CreateSceneActor, 0, 1),
        (Call::SpawnInteractionActor, 90, 0),
    ] {
        let mut world = controlled_world();
        world.field_camera = Some(Default::default());
        let setup = script(&[
            (spawn, &[500, 0, 0, 0, 0, 1, behavior, speed]),
            (Call::SetActorProperty, &[500, 0, 300]),
            (Call::SetActorProperty, &[500, 6, 1]),
            (Call::GetActorProperty, &[500, 34]),
        ]);
        let movement = commands![MoveActor(500, 12, 0, 0, 3)];
        let mut events = runtime(
            program_record(&setup, &movement, 0, 500),
            enemy_resources(),
            world,
        );
        checkpoints! { events;
            now: events.actor(500).collidable => spawn != Call::SpawnInteractionActor;
            after(5): events.actor(500).position => [0.; 3],
                events.actor(500).movement_speed() => speed as f32,
                events.result() => i32::from(behavior as u8), events.interact(500).unwrap();
            after(5): events.actor(500).position => [12., 0., 0.];
        }
    }
}

#[test]
fn despawned_models_stop_existing_before_their_final_presentation() {
    scene! {
        from controlled_world(), enemy_resources();
        main: SpawnActor(500, 0, 0, 0, 0, 1, 0, 0), ActorExists(500);
        event: DespawnActor(500), ActorExists(500);
        check e;
        now: e.result() => 1;
        confirm(1): e.result() => 0, e.has_actor(500);
        after(1): !e.has_actor(500);
    }
}

#[test]
fn scene_script_keys_address_the_first_instance_and_despawn_every_copy() {
    let events = scene! {
        from Default::default(), locator_resources(24);
        main: CreateSceneActor(1010, 10, 20, 30, 0, 24, 0, 0),
            CreateSceneActor(1010, 40, 50, 60, 0, 24, 0, 0),
            SetActorProperty(1010, 8, 80);
    };
    assert_eq!(events.world.actors.len(), 2);
    let first = events.actor(1010);
    assert_eq!(first.position, [10., 20., 30.]);
    assert_eq!(first.opacity, 80);
    let copy = events
        .world
        .actors
        .iter()
        .find(|(id, _)| **id != 1010)
        .unwrap()
        .1;
    assert_eq!(copy.position, [40., 50., 60.]);
    assert_ne!(first.instance, copy.instance);
    assert_eq!(copy.opacity, 255);
    let events = scene! { from events.world, Default::default(); main: DespawnActor(1010); };
    assert!(events.world.actors.is_empty());
}

#[test]
fn field_texture_clock_pauses_resumes_and_resets_through_native_commands() {
    use resonance_content::field::{
        FieldTextureAnimation, RenderValue, TextureClock, TextureControl, TextureMotion,
    };
    let track = |texture, clock, velocity, control| FieldTextureAnimation {
        actor: RenderValue::Fixed(1),
        texture: RenderValue::Setting(texture),
        clock,
        motion: TextureMotion::Scroll {
            velocity,
            wave: None,
            restart_ticks: None,
        },
        control,
    };
    let animations = vec![
        track(
            0,
            TextureClock::Field,
            [0.25, 0.],
            Some(TextureControl::ResetUnless { setting: 1 }),
        ),
        track(
            3,
            TextureClock::Field,
            [0., 0.5],
            Some(TextureControl::ResetUnless { setting: 2 }),
        ),
        track(4, TextureClock::UnconditionalActor, [-0.125, 0.], None),
    ];
    let command = |world, settings: &[(i32, i32)]| {
        let mut code = Vec::new();
        for &(selector, value) in settings {
            native(&mut code, Call::ConfigureRendering, &[selector, value]);
        }
        code.push(0x20ff);
        run_main(
            &code,
            ResourceLibrary {
                texture_animations: animations.clone(),
                ..Default::default()
            },
            world,
        )
    };
    let offsets = |events: &EventRuntime| {
        events
            .world
            .texture_animation_states
            .iter()
            .map(|state| state.offset)
            .collect::<Vec<_>>()
    };
    let mut world = actor_world(1, 1);
    // Apply each setting change to the preceding world. The field animation
    // clock pauses independently from the effects used by unconditional actors.
    let initial: &[(i32, i32)] = &[(0, 11), (1, 1), (2, 0), (3, 22), (4, 33), (128, 1)];
    for (settings, updates, [x, y, z], clocks) in [
        (initial, 4, [1., 0., -0.5], None),
        (&[(0, 77), (2, 1)], 2, [1.5, 1., -0.75], None),
        (&[(1, 0)], 1, [0., 1.5, -0.875], Some((7, 7))),
        (&[(128, 0)], 2, [0., 1.5, -1.125], Some((7, 7))),
        (&[(1, 1), (128, 1)], 1, [0.25, 2., -1.25], Some((8, 10))),
    ] {
        let mut events = command(world, settings);
        let expected = [[x, 0.], [0., y], [z, 0.]];
        assert_eq!(offsets(events.after(updates)), expected, "{settings:?}");
        world = events.world;
        if let Some((field, effect)) = clocks {
            assert_eq!(world.texture_animation_tick, field, "{settings:?}");
            assert_eq!(world.texture_animation_effect_tick, effect, "{settings:?}");
        }
        if settings == [(128, 0)] {
            assert_eq!(world.effect_tick, 9);
        }
    }
    let mut events = command(world, &[(129, 0)]);
    checkpoints! { events;
        now: offsets(&events) => [[0.; 2]; 3], events.world.texture_animation_tick => 0,
            events.world.texture_animation_effect_tick => 10,
            events.world.texture_bindings => [(0, 77), (1, 1), (2, 1), (3, 22), (4, 33)].into();
        after(1): offsets(&events) => [[0.25, 0.], [0., 0.5], [-0.125, 0.]],
            events.world.texture_animation_tick => 1,
            events.world.texture_animation_effect_tick => 11;
    }
}

#[test]
fn invisible_interaction_actors_remain_ring_targets_while_ordinary_locators_do_not() {
    let events = scene! {
        from Default::default(), locator_resources(24);
        main: CreateSceneActor(1, 0, 0, 0, 0, 24, 0, 0),
            SpawnInteractionActor(2, 0, 0, 0, 0, 24, 0, 0),
            SpawnActor(3, 0, 0, 0, 0, 24, 0, 0),
            SpawnActor(4, 0, 0, 0, 0, 24, 0, 0),
            SetActorProperty(4, 48, 0);
    };
    let [ordinary, interaction] = [events.actor(1), events.actor(2)];
    checkpoints! { events;
        now: !ordinary.visible && !interaction.visible, !ordinary.projectile_target(),
            interaction.projectile_target(), interaction.role => ActorRole::Interaction,
            events.actor(3).ring_contact_disabled, !events.actor(3).projectile_target(),
            events.actor(4).projectile_target();
    }
}

#[test]
fn mapped_buttons_preserve_edges_and_honor_the_native_pause_override() {
    use input::Button::{Menu, Ring};
    let mut input = input::Input::default();
    let read = |input, player, mode, paused| {
        let mut world = GameWorld::default();
        world.input = input;
        world.mapped_input_disabled = paused;
        let code = commands![ReadMappedInput(player, mode)];
        run_main(&code, Default::default(), world).result()
    };
    input.sample([Ring, Menu].into_iter().collect(), Default::default());
    assert_eq!(read(input, 1, 1, false), 0x0c00);
    assert_eq!(read(input, 1, 1, true), 0);
    assert_eq!(read(input, 1, 0x8001, true), 0x0c00);
    input.sample([Ring].into_iter().collect(), Default::default());
    assert_eq!(read(input, 1, 0, false), 0x0400);
    assert_eq!(read(input, 1, 1, false), 0);
    assert_eq!(read(input, 1, 2, false), 0x0800);
    assert_eq!(read(input, 2, 0, false), 0);
    assert_eq!(read(input, -1, 0, false), 0x0400);
    input.sample(Default::default(), Default::default());
    assert_eq!(read(input, 1, 2, false), 0x0400);
    // A tap latched between fixed updates survives an already-released button.
    input.sample(Default::default(), [Ring].into_iter().collect());
    assert_eq!(read(input, 1, 1, false), 0x0400);
}

#[test]
fn current_field_query_uses_the_owning_scene() {
    for map in [96, 219, 3000] {
        let mut world = GameWorld::default();
        let resources = scene_resources();
        let key: resonance_content::field::document::Key =
            resources.library.as_ref().unwrap().native_key(map).unwrap();
        world.current_field = Some(key.clone());
        let events = scene! { from world, resources; main: GetCurrentField(); };
        assert_eq!(events.value(0x20), ResourceLibrary::asset(&key));
    }
}

#[test]
fn scenery_can_be_paused_in_its_creation_update_and_resumed_later() {
    use animation::slot;
    let resources = bound_model(7, 7, model([slot::IDLE], 120));
    let world = controlled_world();
    let mut events = scene! {
        from world, resources;
        main: CreateSceneActor(6010, 0, 0, 0, 0, 7, 0, 0), SetActorAnimationFlags(6010, 2);
        event: SetActorAnimationFlags(6010, 0);
    };
    for _ in 0..300 {
        let animation = events.animation(6010);
        assert_eq!(animation.sample(events.tick(), 0, 120.), 0.);
        events.after(1);
    }
    events.confirm(20);
    assert!(events.animation(6010).sample(events.tick(), 0, 120.) > 0.);
}

#[test]
fn native_music_requests_decode_before_reaching_the_mixer() {
    let resources = scene_resources();
    let song = resources
        .library
        .as_ref()
        .unwrap()
        .native_key::<resonance_content::music::Definition>(10)
        .unwrap();
    // Both selectors play the same recording, but only 97 is a jingle.
    let events = scene! {
        from Default::default(), resources;
        main: AudioCommand(10),
            AudioCommand(-2),
            AudioCommand(97),
            AudioCommand(-3),
            AudioCommand(-1);
    };
    assert!(matches!(
        events.audio(),
        [
            AudioCommand::Named(NamedAudioCommand::Music { music, mode: MusicMode::Background }),
            AudioCommand::Music(MusicCommand::Suspend),
            AudioCommand::Named(NamedAudioCommand::Music { music: selected_jingle, mode: MusicMode::Jingle }),
            AudioCommand::Music(MusicCommand::Resume),
            AudioCommand::Music(MusicCommand::Stop)
        ] if music == &song && selected_jingle == &song
    ));
    assert!(MusicCommand::try_from(-4).is_err());
}

#[test]
#[ignore = "requires cooked party definitions; no devices"]
fn terminal_session_screens_suspend_the_scene_until_its_owner_retires_it() {
    use resonance_events::session_screen::Target;
    for (setting, target) in [(13, Target::Title), (14, Target::GameOver)] {
        let code = commands![ConfigureSession(setting, 0), SetEventBit(2000)];
        let mut events = party_runtime(&code, &[0x20ff]);
        let request = events.world.screen_request.clone().unwrap();
        assert_eq!(request.target, target);
        assert!(!events.player_has_control());
        let tick = events.tick();
        assert_eq!(events.after(3).tick(), tick);
        assert!(!events.flag(2000));
        assert!(request.operation.is_pending());
        events.cancel();
        assert!(events.world.screen_request.is_none());
        assert_eq!(
            request.operation.progress().outcome,
            Some(resonance_events::Outcome::Cancelled)
        );
    }
}

#[test]
#[ignore = "requires cooked party definitions; no devices"]
fn credits_wait_for_playback_then_resume_without_changing_menu_results() {
    let code = commands![ConfigureSession(18, 0), SetEventBit(2000)];
    let (world, resources) = cooked_party();
    let mut memory = symphonia_script::vm::Memory::default();
    memory.write(0x24, Width::S32, 17).unwrap();
    memory.write(0x28, Width::S32, 23).unwrap();
    let mut events = from_memory(&code, resources, world, memory);
    let request = events.world.screen_request.clone().unwrap();
    checkpoints! { events;
        now: request.target => resonance_events::session_screen::Target::Credits;
        after(4): !events.flag(2000),
            matches!(events.audio(), [AudioCommand::Music(MusicCommand::Stop)] );
    }
    events
        .world
        .screen_request
        .take()
        .unwrap()
        .operation
        .complete(Some(0))
        .unwrap();
    checkpoints! { events;
        after(1): events.flag(2000), events.result() => 0, events.audio().len() => 1,
            events.scalar(0x24) => 17, events.scalar(0x28) => 23;
    }
}

#[test]
fn missing_cooked_destination_is_owned_by_the_scene_loader() {
    let resources = scene_resources();
    let key: resonance_content::field::document::Key =
        resources.library.as_ref().unwrap().native_key(340).unwrap();
    let mut events = scene! {
        from GameWorld::default(), resources;
        main: PreloadField(340), ChangeField(340, 10, 20, 30, 90);
    };
    assert_eq!(events.world.preload_field, Some(key.clone()));
    let request = events.world.field_transition.as_ref().unwrap().clone();
    checkpoints! { events;
        now: request.map => key;
        after(3): request.operation.is_pending(), !events.player_has_control();
    }
}

#[test]
fn world_exits_decode_landmarks_separately_from_field_positions() {
    for keyed in [false, true] {
        let mut code = Vec::new();
        if keyed {
            arg(&mut code, 3000);
            code.extend([0x1200, 0x100, 0x3000, 0x4000]);
            for value in [999, -888, 6] {
                arg(&mut code, value)
            }
            code.extend([0x2000 | u16::from(Call::ChangeField as u8), 0x20ff]);
        } else {
            code = commands![ChangeField(3000, 257, 999, -888, 6)];
        }
        let resources = scene_resources();
        let location: resonance_content::overworld::landmarks::Key =
            resources.library.as_ref().unwrap().native_key(257).unwrap();
        let mut memory = symphonia_script::vm::Memory::default();
        if keyed {
            memory
                .write_value(0x100, Width::S32, &ResourceLibrary::asset(&location))
                .unwrap();
        }
        let mut events = from_memory(&code, resources, GameWorld::default(), memory);
        assert!(events.world.field_transition.is_none());
        let request = events.world.world_transition.as_ref().unwrap().clone();
        checkpoints! { events;
            now: request.target => WorldTarget::Landmark { key: location, direction: 6 },
                request.operation.is_pending(), !events.player_has_control();
            after(3): request.operation.is_pending();
        }
        events.cancel();
        assert!(!request.operation.is_pending());
        assert!(events.world.world_transition.is_none());
    }
}

fn field_task(source: &str) -> Arc<Program> {
    let sources = std::collections::BTreeMap::from([("test".into(), source.into())]);
    Arc::new(
        symphonia_script_compiler::compile("test", &sources, &authored::native_declarations())
            .unwrap()
            .program,
    )
}

#[test]
fn cancelled_child_world_transfer_releases_the_foreground() {
    let source = r#"
        script field;
        use game::field;
        use game::world;
        asset Place: world::Location = "world/locations/scene-257";
        pub task main() {
            field::release_control();
            await field::next_update();
            let child = spawn travel(6);
            await child;
        }
        pub task travel(direction: i32) { await world::enter(Place, direction); }
    "#;
    let mut events = scene! { from controlled_world(), scene_resources(); };
    let tasks = field_task(source);
    let root = events
        .start_authored(tasks.clone(), "test::main", &[])
        .unwrap();
    assert!(events.after(1).player_has_control());
    events.after(1);
    let transfer = events
        .world
        .world_transition
        .as_ref()
        .unwrap()
        .operation
        .clone();
    assert!(!events.player_has_control());
    events.cancel_authored(root).unwrap();
    assert_eq!(transfer.progress().outcome, Some(Outcome::Cancelled));
    assert!(events.world.world_transition.is_none());
    assert!(events.player_has_control());

    events
        .start_authored(tasks, "test::travel", &[8.into()])
        .unwrap();
    let error = events.step().unwrap_err();
    assert!(
        format!("{error:#}").contains("world exit direction"),
        "{error:#}"
    );
    assert!(events.world.world_transition.is_none());
}

#[test]
fn landmark_entry_is_exclusive_and_supplies_the_native_direction_word() {
    let child = commands![YieldCommand(0, 1)];
    let world = controlled_world();
    let resources = scene_resources();
    let location: resonance_content::overworld::landmarks::Key =
        resources.library.as_ref().unwrap().native_key(42).unwrap();
    let mut events = runtime(program_kind(&[0x20ff], &child, 1), resources, world);
    checkpoints! { events;
        now: events.enter_landmark(&location, 6).unwrap(),
            !events.enter_landmark(&location, 2).unwrap(), events.scalar(0x24) => 6,
            events.enter_landmark(&location, 8).is_err();
        after(2): events.player_has_control(), events.enter_landmark(&location, 2).unwrap(),
            events.scalar(0x24) => 2;
    }
}

#[test]
fn world_entrance_preserves_fog_and_fixed_destination_camera_coordinates() {
    let events = scene! {
        from GameWorld::default(), scene_resources_for([29]);
        main: SelectCamera(-1),
            ConfigureCameraParameters(43, -2852, 434, -53, -1006, 141, 1, 1),
            ConfigureCameraParameters(..[0; 8]),
            ConfigureCameraFog(1, 1000, 14000, 150, 130, 130),
            ChangeField(29, -360, -424, 11, 0);
    };
    let camera = &entry_camera(&events).camera;
    assert_eq!(camera.position_bounds, [[43.; 2], [-2852.; 2], [434.; 2]]);
    assert_eq!(camera.target_bounds, [[-53.; 2], [-1006.; 2], [141.; 2]]);
    assert_eq!(
        camera.fog,
        Some(camera::Fog {
            start: 1000.,
            end: 14000.,
            color: [150, 130, 130]
        })
    );
    let current = events.camera().current();
    assert!(current.fog.is_none());
    assert_eq!(current.position_bounds, [[-100000., 100000.]; 3]);
}

#[track_caller]
fn program(main: &[u16], child: &[u16]) -> Arc<Program> {
    program_kind(main, child, 2)
}

#[track_caller]
fn program_kind(main: &[u16], child: &[u16], kind: u16) -> Arc<Program> {
    program_record(main, child, kind, 42)
}

#[track_caller]
fn program_record(main: &[u16], child: &[u16], kind: u16, key: u32) -> Arc<Program> {
    bytecode::decode(bytecode::scenario(main, &[(kind, key, child)])).unwrap()
}

#[track_caller]
fn program_with_dialogue(
    main: &[u16],
    child: &[u16],
    kind: u16,
    key: u32,
    lines: &str,
) -> Arc<Program> {
    let words = bytecode::scenario(main, &[(kind, key, child)]);
    Arc::new(resonance_content::test_support::dialogue_program(
        &words, lines,
    ))
}

#[track_caller]
fn from_memory(
    code: &[u16],
    resources: ResourceLibrary,
    world: GameWorld,
    memory: symphonia_script::vm::Memory,
) -> EventRuntime {
    let program = program(code, &[0x20ff]);
    EventRuntime::with_state(program, Arc::new(resources), world, memory).unwrap()
}

#[track_caller]
fn run_main(code: &[u16], resources: ResourceLibrary, world: GameWorld) -> EventRuntime {
    runtime(program(code, &[0x20ff]), resources, world)
}

#[track_caller]
fn runtime(program: Arc<Program>, resources: ResourceLibrary, world: GameWorld) -> EventRuntime {
    EventRuntime::with_state(program, Arc::new(resources), world, Default::default()).unwrap()
}

fn scene_resources() -> ResourceLibrary {
    scene_resources_for([29, 96, 136, 219, 332, 340, 416, 3000])
}
fn scene_resources_for(ids: impl IntoIterator<Item = u32>) -> ResourceLibrary {
    static SOURCE: std::sync::OnceLock<Library> = std::sync::OnceLock::new();
    let library=SOURCE.get_or_init(||menu_source::library_with(|root| {
        use menu_source::write;
        use serde_json::json;
        let fields=[29,96,136,219,332,340,416,3000];
        for id in fields {
            write(root,&format!("fields/scene-{id}/field.jsonc"),&json!({"script":"fields/test/scenario.sym","scene":"fields/test/scene.glb","actors":"fields/test/actors.jsonc"}))?;
        }
        write(root,"bindings/fields.jsonc",&fields.into_iter().map(|id|(id.to_string(),format!("fields/scene-{id}"))).collect::<std::collections::BTreeMap<_,_>>())?;
        for id in [42,257,271] {
            write(root,&format!("world/locations/scene-{id}/location.jsonc"),&json!({"world":"sylvarant","position":[100.,100.],"radius":10.,"name":format!("Location {id}"),"event":if id==42 {Some(json!({"kind":"native","selector":42}))}else{None}}))?;
        }
        write(root,"bindings/world-locations.jsonc",&[42,257,271].into_iter().map(|id|(id.to_string(),format!("world/locations/scene-{id}"))).collect::<std::collections::BTreeMap<_,_>>())?;
        write(root,"movies/scene/movie.jsonc",&json!({"file":"movies/scene/movie.m1v","audio":"movies/scene/audio.flac"}))?;
        write(root,"bindings/movies.jsonc",&json!({"8":"movies/scene"}))?;
        write(root,"audio/sounds/scene-voice/sound.jsonc",&json!({"kind":"voice","source":{"silence":{"frames":3200,"sample_rate":48000,"channels":1}}}))?;
        write(root,"bindings/voices.jsonc",&json!({"655361":"audio/sounds/scene-voice"}))?;
        for id in [132,154,164,181,236,318,390] {
            write(root,&format!("audio/sounds/scene-{id}/sound.jsonc"),&json!({"kind":"effect","file":format!("audio/sounds/scene-{id}/sound.flac")}))?;
        }
        write(root,"bindings/sounds.jsonc",&[132,154,164,181,236,318,390].into_iter().map(|id|(id.to_string(),format!("audio/sounds/scene-{id}"))).collect::<std::collections::BTreeMap<_,_>>())?;
        write(root,"audio/music/scene/music.jsonc",&json!({"file":"audio/music/scene/music.flac"}))?;
        write(root,"bindings/music.jsonc",&json!({"10":"audio/music/scene","97":"audio/music/scene"}))?;
        write(root,"world/models/scene/model.jsonc",&json!({"parts":[{"mesh":"world/models/scene/model.glb"}]}))?;
        write(root,"world/world.jsonc",&json!({
            "script":"world/scenario.sym","movement":"world/movement.jsonc","encounters":"world/encounters.jsonc",
            "continents":{"sylvarant":"world/sylvarant.jsonc","tethe_alla":"world/tethealla.jsonc"},
            "dust":["world/dust.ktx2","world/dust.ktx2","world/dust.ktx2","world/dust.ktx2"],"skies":["world/models/scene","world/models/scene"],
            "sky_fog_colors":[[0,0,0],[0,0,0]]
        }))?;
        for id in [516,518] {
            write(root,&format!("world/cinematics/scene-{id}/cinematic.jsonc"),&json!({"world":"sylvarant","camera":"world/cinematics/scene.glb","presentation":{"fade":{"end_rate":1}},"actors":{"1":"world/models/scene"}}))?;
        }
        write(root,"bindings/world-cinematics.jsonc",&json!({"516":"world/cinematics/scene-516","518":"world/cinematics/scene-518"}))
    }).unwrap().1);
    ResourceLibrary {
        library: Some(library.clone()),
        fields: library
            .catalogue()
            .unwrap()
            .select(ids.into_iter().map(|id| library.native_key(id).unwrap()))
            .unwrap(),
        ..Default::default()
    }
}
fn asset_root() -> std::path::PathBuf {
    std::env::var_os("RESONANCE_TEST_ASSETS")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| {
            std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../local/cooked")
        })
}
fn character_key(library: &Library, id: u32) -> characters::Key {
    library.native_key(id).unwrap()
}

fn key<T: resonance_content::resources::Resource>(
    resources: &ResourceLibrary,
    id: i32,
) -> resonance_content::resources::Key<T> {
    resources.key(&NativeValue::Scalar(id)).unwrap()
}

fn party_world(party: party::Party) -> GameWorld {
    let mut world = GameWorld::default();
    world.party = Some(party);
    world
}

fn party_fixture(library: Library, data: Arc<SessionData>) -> (GameWorld, ResourceLibrary) {
    let party = party::Party::new(&data, Default::default()).unwrap();
    let resources = ResourceLibrary {
        library: Some(library),
        session_data: Some(data),
        ..Default::default()
    };
    (party_world(party), resources)
}

fn cooked_party() -> (GameWorld, ResourceLibrary) {
    let data = Arc::new(common::session(&asset_root()));
    party_fixture(data.namespace.clone().unwrap(), data)
}

fn party_runtime(main: &[u16], child: &[u16]) -> EventRuntime {
    let (world, resources) = cooked_party();
    runtime(program(main, child), resources, world)
}
fn saved_world(events: &EventRuntime) -> (GameWorld, symphonia_script::vm::Memory) {
    let saved: SavedProgress =
        serde_json::from_slice(&serde_json::to_vec(&events.save_progress().unwrap()).unwrap())
            .unwrap();
    saved
        .into_state(events.resources().session_data.as_ref().unwrap())
        .unwrap()
        .into_world()
}

fn reload(events: &EventRuntime, main: &[u16], child: &[u16]) -> EventRuntime {
    let resources = Arc::new(ResourceLibrary {
        library: events.resources().library.clone(),
        session_data: events.resources().session_data.clone(),
        ..Default::default()
    });
    let (world, memory) = saved_world(events);
    EventRuntime::with_state(program(main, child), resources, world, memory).unwrap()
}
fn world_with_player(resources: &ResourceLibrary, model: u32, position: [f32; 3]) -> GameWorld {
    let party =
        party::Party::new(resources.session_data.as_ref().unwrap(), Default::default()).unwrap();
    let mut actor = resources.actor(model, position, Some(&party)).unwrap();
    actor.party_member = true;
    let mut world = party_world(party);
    world.controlled_actor = 1;
    world.insert_actor(1, actor);
    world
}

fn modeled_party_resources() -> ResourceLibrary {
    use resonance_content::{field::document, resources::NativeBindings};
    static SOURCE: std::sync::OnceLock<ResourceLibrary> = std::sync::OnceLock::new();
    SOURCE.get_or_init(|| {
        let (_, library) = menu_source::library_with(|root| {
            let mut bindings = std::collections::BTreeMap::new();
            for id in 1..=9 {
                let character = menu_source::character(id);
                let body = format!("models/field/member-{id}");
                let costume = format!("costumes/test-{id}");
                menu_source::write(root, &format!("{costume}/costume.jsonc"), &serde_json::json!({"character":character,"field":body}))?;
                menu_source::write(root, &format!("{body}/model.jsonc"), &serde_json::json!({
                    "character":character,"native_resource":id,"parts":[{"mesh":"models/field/fixture.glb"}]}))?;
                bindings.insert(id.to_string(), body);
            }
            menu_source::write(root, "models/field/scene-player/model.jsonc", &serde_json::json!({
                "parts":[{"mesh":"models/field/scene-player.glb"}]}))?;
            menu_source::write(root, "characters/guest/character.jsonc", &serde_json::json!({"name":"Guest"}))?;
            bindings.insert("398".into(), "models/field/scene-player".into());
            menu_source::write(root, document::MODELS, &bindings)?;
            // Two explicit script selectors deliberately address one source owner.
            let mut characters: std::collections::BTreeMap<_,_> = (1..=9).map(|id| (id.to_string(),menu_source::character(id))).collect();
            characters.insert("10".into(),menu_source::character(1));
            menu_source::write(root,"bindings/characters.jsonc",&characters)
        }).unwrap();
        let files = menu_source::files(&library).unwrap();
        let data = Arc::new(SessionData::load(&files).unwrap());
        let menu = data.rules.clone();
        let catalogue = library.catalogue::<document::Model>().unwrap();
        let bindings = library.document::<NativeBindings<document::Model>>(document::MODELS).unwrap().iter()
            .map(|(id,key)| (i32::try_from(id).unwrap(), (ResourceKind::Model,u32::try_from(catalogue.resolve(key).unwrap()).unwrap())))
            .collect();
        let models = catalogue.iter().map(|(key,entry)| {
            let handle = u32::try_from(catalogue.resolve(key).unwrap()).unwrap();
            (handle,ModelResource { key:Some(key.clone()),character:entry.character.clone(),native_resource:entry.native_resource,
                ..model([animation::slot::IDLE,36], if entry.character.is_some() {60} else {40}) })
        }).collect();
        ResourceLibrary {library:Some(library),session_data:Some(data),menu_data:menu,bindings,models,..Default::default()}
    }).clone()
}

fn locator_resources(handle: i32) -> ResourceLibrary {
    ResourceLibrary {
        locators: [handle].into(),
        ..Default::default()
    }
}

fn model_resources(handle: u32, model: ModelResource) -> ResourceLibrary {
    ResourceLibrary {
        models: [(handle, model)].into(),
        ..Default::default()
    }
}

fn bound_model(id: i32, handle: u32, model: ModelResource) -> ResourceLibrary {
    ResourceLibrary {
        bindings: [(id, (ResourceKind::Model, handle))].into(),
        ..model_resources(handle, model)
    }
}

fn named_model(names: impl IntoIterator<Item = impl Into<String>>) -> ModelResource {
    ModelResource {
        names: names.into_iter().map(Into::into).collect(),
        ..Default::default()
    }
}

fn skeleton(
    nodes: &[(&str, Option<u16>, [f32; 3])],
) -> Arc<resonance_content::animation::Skeleton> {
    use resonance_content::animation::{Bone, Skeleton, Transform};
    let bones = nodes
        .iter()
        .map(|&(name, parent, translation)| Bone {
            name: name.into(),
            parent,
            parent_transform: None,
            shadow_bounds: true,
            bind: Transform {
                translation,
                ..Default::default()
            },
        })
        .collect();
    Arc::new(Skeleton { bones })
}

fn skeletal_model(nodes: &[(&str, Option<u16>, [f32; 3])]) -> ModelResource {
    let mut model = named_model(nodes.iter().map(|node| node.0));
    model.attachments.skeleton = Some(skeleton(nodes));
    model
}

fn model(slots: impl IntoIterator<Item = u16>, duration_ticks: u32) -> ModelResource {
    ModelResource {
        clips: slots
            .into_iter()
            .map(|slot| {
                (
                    slot,
                    AnimationClip {
                        duration_ticks,
                        attachments: Default::default(),
                    },
                )
            })
            .collect(),
        ..Default::default()
    }
}

#[test]
fn scripted_clips_advance_and_hold_the_wrapped_frame_while_patrol_is_paused() {
    let source = r#"
        script field;
        use game::actors;
        use game::field;
        pub task main(actor: actors::Actor) {
            actors::move_to(actor, 10, 0, 0, actors::Pace::Duration(1ticks));
            await field::next_update();
            actors::play_animation(actor, actors::Clip::Talk, 0ticks, false);
            while !actors::animation_finished(actor) {
                await field::next_update();
            }
            actors::play_animation(actor, actors::Clip::Idle, 0ticks, true);
            await field::wait_ticks(15ticks);
            if !actors::animation_finished(actor) {
                actors::stop_animation(actor);
            }
        }
    "#;
    let mut world = field_world();
    world.input_enabled = true;
    world.controlled_actor = 2;
    let mut npc = Actor::new(1, [0.; 3]);
    npc.autonomy = Some(resonance_events::Autonomy::new(
        resonance_events::Behavior::FollowPath,
        2.,
        npc.position,
    ));
    npc.path.count = 1;
    npc.path.points[0] = [100., 0., 0.];
    world.insert_actor(1, npc);
    let actor = world.authored_actor(1).unwrap();
    let resources = model_resources(1, model([animation::slot::IDLE, animation::slot::TALK], 10));
    let mut events = scene! { from world, resources; };
    events
        .start_authored(field_task(source), "test::main", &[actor.into()])
        .unwrap();
    assert_eq!(events.after(14).actor(1).position, [10., 0., 0.]);
    assert!(events.after(16).player_has_control());
    let clip = events.actor(1).field_model_animation().unwrap();
    assert_eq!(clip.sample(events.world.tick, 0, 10.), 5.);
    assert_eq!(clip.rate, 0.);
}

#[test]
fn wing_profiles_follow_their_models_and_keep_instance_state_isolated() {
    let resource = 10;
    for id in [20, 30] {
        let wings = skeletal_model(&[("tip", None, [100., 0., 0.])]);
        let resources = model_resources(resource, wings);
        let mut world = controlled_world();
        let mut wing = Actor::new(resource, [200., 0., 0.]);
        wing.set_wings(WingStyle::Layered);
        world.insert_actor(id, wing);
        let mut events = scene! { from world, resources; event: DespawnActor(2); };
        assert_eq!(events.after(4).world.billboards.len(), 1);
        let spark = events.particles().next().unwrap();
        assert!((285. ..=316.).contains(&spark.position[0]));
        assert!((-15. ..=16.).contains(&spark.position[1]));
        events.actor_mut(id).appearance.model_hidden = true;
        assert_eq!(events.after(4).world.billboards.len(), 1);

        events
            .world
            .insert_actor(2, Actor::new(resource, [1000., 0., 0.]));
        let wing = events.actor_mut(id);
        wing.appearance.model_hidden = false;
        wing.attachment = Some(resonance_events::Attachment {
            actor: 2,
            bone: "tip".into(),
        });
        events.after(1);
        events.confirm(4);
        let spark = events.particles().last().unwrap();
        assert!((1385. ..=1416.).contains(&spark.position[0]));

        // A replacement wing must not inherit the old instance's attachment frame.
        let mut replacement = Actor::new(resource, [200., 0., 0.]);
        replacement.set_wings(WingStyle::Layered);
        replacement.attachment = Some(resonance_events::Attachment {
            actor: 2,
            bone: "tip".into(),
        });
        events.world.insert_actor(id, replacement);
        assert!(events.step().is_err());
    }
    let mut world = GameWorld::default();
    let mut wing = Actor::new(resource, [200., 0., 0.]);
    wing.set_wings(WingStyle::Echo);
    world.insert_actor(40, wing);
    let mut events = scene! { from world, ResourceLibrary::default(); };
    events.after(8);
    events.actor_mut(40).position[0] = 400.;
    events.after(8);
    let wings = events.actor(40).wings.as_ref().unwrap();
    let echoes = [0, 1].map(|pass| wings.layer(pass, events.tick()).echo.unwrap());
    assert_eq!(echoes.map(|echo| echo.position[0]), [200., 400.]);
    assert_eq!(echoes[0].rgba(events.tick()), [32, 32, 64, 255]);
}

#[test]
fn sparse_attachments_emit_each_tick_with_affine_parents_fractional_rate_and_pose_delay() {
    use resonance_content::animation::{
        Channel, FRAME_HZ, Interpolation, Motion, NodeTrack, Track, Transform,
    };
    let skeleton = skeleton(&[("parent", None, [0.; 3]), ("attachment", Some(0), [0.; 3])]);
    // These two TRS nodes compose the original sheared parent matrix.
    fn constant<const N: usize>(value: [f32; N]) -> Option<Channel<N>> {
        Some(Channel {
            interpolation: Interpolation::Step,
            times: vec![0.],
            values: vec![value],
        })
    }
    let affine_node = |rotation, scale| NodeTrack {
        visibility: None,
        bind: Transform::default(),
        translation: constant([0.; 3]),
        rotation: constant(rotation),
        scale: constant(scale),
    };
    let attachment_track = |times, values| Track {
        bone: 1,
        nodes: vec![Arc::new(NodeTrack {
            visibility: None,
            translation: Some(Channel {
                interpolation: Interpolation::Linear,
                times,
                values,
            }),
            ..NodeTrack::new(Transform::default())
        })],
    };
    let motion = Motion {
        duration_frames: 2.,
        tracks: vec![
            Track {
                bone: 0,
                nodes: vec![
                    affine_node(
                        [0.705_138_8, 0.052_718_69, 0.052_718_69, 0.705_138_8],
                        [2.079_707_6, 1., 0.961_673_6],
                    )
                    .into(),
                    affine_node(
                        [-0.698_387_9, -0.110_699_29, -0.110_699_29, 0.698_387_9],
                        [1.; 3],
                    )
                    .into(),
                ],
            },
            attachment_track(vec![0., 2. / FRAME_HZ], vec![[0., 1., 3.], [8., 1., 3.]]),
        ],
    };
    let motion = Arc::new(Motion::decode(&motion.encode(&skeleton).unwrap()).unwrap());
    let mut model = model([12, 13], 4);
    model.names = vec!["parent".into(), "attachment".into()];
    model.attachment_pose_delay = 1;
    model.clips.get_mut(&12).unwrap().attachments =
        Some(AttachmentPose::new(skeleton.clone(), motion).unwrap());
    let layer = Motion {
        duration_frames: 2.,
        tracks: vec![attachment_track(vec![0.], vec![[4., 5., 6.]])],
    };
    model.clips.get_mut(&13).unwrap().attachments =
        Some(AttachmentPose::new(skeleton, Arc::new(layer)).unwrap());
    let resources = model_resources(1, model);
    let mut actor = Actor::new(1, [1.9, -1.9, 0.]);
    let mut animation = Animation::new(1, 12, 4, 0);
    animation.rate = 0.5;
    actor.animation = Some(animation);
    actor.scripted_animation = true;
    let world = raw_actor_world(1, actor);
    let mut code = Vec::new();
    for query in [[1, 1]; 5].into_iter().chain([[1, -1], [2, 0]]) {
        native(&mut code, Call::ReadActorAttachment, &query);
        for value in [10, 20] {
            arg(&mut code, value);
        }
        for axis in 0..3 {
            native(&mut code, Call::ReadResultRegister, &[axis]);
            code.extend([0x3000, 0x4000]);
        }
        for value in [0, 0, 0, 25, 255, 0, 0, 0] {
            arg(&mut code, value);
        }
        code.extend([0x2000 | Call::CreateParticle as u16, 0x3000]);
        native(&mut code, Call::YieldCommand, &[0, 1]);
    }
    code.push(0x20ff);
    let mut events = run_main(&code, resources, world);
    // Startup and catch-up run the VM independently of rendered frames.
    assert_eq!(
        events
            .after(6)
            .particles()
            .map(|p| (p.born, p.position))
            .collect::<Vec<_>>(),
        [
            (1, [2., 0., 3.]),
            (2, [2., 0., 3.]),
            (3, [4., 0., 3.]),
            (4, [6., 0., 3.]),
            (5, [8., 0., 3.]),
            (6, [8., 0., 3.]), // An invalidated node preserves the coordinate registers.
            (7, [0.; 3]),      // A missing actor resets them, as in Iselia's locator setup.
        ]
    );
    let actor = events.actor_mut(1);
    actor
        .scenery_animations
        .insert(0, Animation::new(1, 13, 4, 0));
    let point = events
        .resources()
        .attachment_point(events.actor(1), 1, 2)
        .unwrap();
    // The scenery layer moves the emitter, retaining the base's affine parent.
    for (actual, expected) in point.into_iter().zip([12.4, 3.1, 6.]) {
        assert!((actual - expected).abs() < 0.001);
    }
}

#[test]
fn camera_follows_a_slotless_leader_when_switching_to_a_native_member() {
    let resources = modeled_party_resources();
    let guest = characters::Key::new("characters/guest").unwrap();
    let model = resources.resolve(398, ResourceKind::Model).unwrap();
    let mut world = world_with_player(&resources, model, [0.; 3]);
    let mut actor = world.actors.remove(&world.controlled_actor).unwrap();
    let slot = world.party_actor_slot(&resources, &guest).unwrap();
    actor.character = Some(guest);
    world.controlled_actor = slot;
    world.insert_actor(slot, actor);

    let mut code = Vec::new();
    native(&mut code, Call::SelectPartyMember, &[-1]);
    code.extend([0x3000, 0x4000, 0x2000 | Call::SetCameraTargetActor as u16]);
    code.extend(commands![YieldCommand(0, 1), SelectPartyMember(1)]);
    let mut events = run_main(&code, resources, world);
    let target = |e: &EventRuntime| e.camera().current().actor;
    checkpoints! { events;
        now: target(&events) => slot;
        after(1): events.world.controlled_actor => 1, target(&events) => 1;
    }
}

#[test]
fn explicit_party_selection_recreates_the_actor_but_alias_and_query_preserve_it() {
    for selection in [-1, CONTROLLED_ACTOR, 1, 10] {
        let mut resources = modeled_party_resources();
        let body = resources.resolve(1, ResourceKind::Model).unwrap();
        resources.models.get_mut(&body).unwrap().clips = model([animation::slot::IDLE], 58).clips;
        resources
            .models
            .get_mut(&body)
            .unwrap()
            .hidden_nodes
            .insert(7);
        let mut world = world_with_player(&resources, body, [2., 3., 4.]);
        let actor = world.actors.get_mut(&1).unwrap();
        actor.face(90.);
        actor.target_heading = 140.;
        actor.depth_write = false;
        actor.appearance.expression = 3;
        actor.appearance.eyes = Some(EyeBlink { frame: 2, tick: 10 });
        let instance = actor.instance;
        let events = scene! { from world, resources; main: SelectPartyMember(selection); };
        let actor = events.actor(1);
        assert_eq!(actor.position, [2., 3., 4.]);
        assert_eq!((actor.heading, actor.target_heading), (90., 140.));
        if selection > 0 && selection != CONTROLLED_ACTOR {
            assert_ne!(actor.instance, instance);
            assert!(actor.depth_write);
            assert_eq!(actor.appearance.expression, 0);
            assert!(actor.appearance.eyes.is_none());
            assert!(actor.appearance.hidden_nodes.contains(&7));
        } else {
            assert_eq!(actor.instance, instance);
            assert!(!actor.depth_write);
            assert_eq!(actor.appearance.eyes.unwrap().tick, 10);
        }
    }
}

#[test]
fn switching_party_members_immediately_retires_the_previous_camera_target() {
    let task = field_task(
        r#"
        script field;
        use game::actors;
        use game::camera;
        asset Other: game::characters::Character = "characters/test-3";
        pub task main() {
            let previous = actors::controlled();
            actors::show_member(Other);
            camera::set_target_actor(previous);
        }
        "#,
    );
    let resources = modeled_party_resources();
    let base = resources.resolve(1, ResourceKind::Model).unwrap();
    let mut world = world_with_player(&resources, base, [0.; 3]);
    world.input_enabled = true;
    world.field_camera = Some(resonance_events::camera::CameraRig::following(1));
    let mut events = scene! { from world, resources; };
    events.start_authored(task, "test::main", &[]).unwrap();
    let error = format!("{:#}", events.step().unwrap_err());
    assert!(error.contains("actor handle is stale"), "{error}");
    assert_eq!(events.world.controlled_actor, 3);
    assert_eq!(events.world.field_camera.unwrap().current().actor, 3);
}

#[test]
fn replacing_the_player_releases_its_script_id_for_scene_spawns() {
    for delay in [0, 1] {
        let resources = modeled_party_resources();
        let base = resources.resolve(1, ResourceKind::Model).unwrap();
        let mut world = world_with_player(&resources, base, [-500., 0., 0.]);
        world.current_field =
            Some(resonance_content::field::document::Key::new("fields/scene-466").unwrap());
        world.player_size = resonance_events::PlayerSize::Small;
        let other = resources.resolve(3, ResourceKind::Model).unwrap();
        world.insert_actor(
            3,
            resources
                .actor(other, [20., 0., 0.], world.party.as_ref())
                .unwrap(),
        );
        let mut code = Vec::new();
        native(&mut code, Call::YieldCommand, &[0, 1]);
        native(&mut code, Call::SelectPartyMember, &[3]);
        if delay != 0 {
            native(&mut code, Call::YieldCommand, &[0, delay]);
        }
        code.extend(commands![
            SpawnActor(1, 40, 50, 0, 0, 1, 0, 0),
            SetCameraTargetActor(1),
            MoveActor(1, 44, 50, 0, 2),
        ]);
        let mut events = run_main(&code, resources, world);
        let scales = |world: &GameWorld| {
            [1, 3].map(|id| {
                world
                    .field_model_actor(id)
                    .unwrap()
                    .field_model_player_scale(world, id)
            })
        };
        assert_eq!(events.after(1).world.controlled_actor, 3);
        assert_eq!(scales(&events.world), [0.4, 1.]);
        let outgoing = events.world.field_model_actor(1).unwrap();
        checkpoints! { events;
            now: outgoing.field_model_pose().visible();
            after(1): scales(&events.world) => [1., 0.4];
        }
        events.after(3);
        let lloyd = events.actor(1);
        checkpoints! { events;
            now: lloyd.visible, lloyd.position => [44., 50., 0.],
                events.world.actors.values().filter(|a| a.resource == Some(base)).count() => 1,
                events.camera().current().actor => 1;
        }
    }
}

#[test]
fn player_model_swaps_preserve_position_and_restore_the_selected_member() {
    let resources = modeled_party_resources();
    let base = resources.resolve(1, ResourceKind::Model).unwrap();
    let scene = resources.resolve(398, ResourceKind::Model).unwrap();
    let mut world = world_with_player(&resources, base, [20., 30., 40.]);
    world.input_enabled = true;
    let actor = world.actors.get_mut(&1).unwrap();
    actor.face(135.);
    let mut events = scene! {
        from world, resources;
        main: SetPlayerModel(398), YieldCommand(0, 2), SelectPartyMember(CONTROLLED_ACTOR);
    };
    let actor = events.actor(1);
    checkpoints! { events;
        now: actor.resource => Some(scene), actor.animation.as_ref().unwrap().resource => scene,
            actor.position => [20., 30., 40.], actor.heading => 135.,
            actor.autonomy.as_ref().unwrap().behavior => resonance_events::Behavior::Player;
        after(3): events.world.controlled_actor => 1, events.actor(1).resource => Some(base),
            events.actor(1).position => [20., 30., 40.];
    }
}

#[test]
fn uncovered_exsphere_stays_uncovered_when_lloyd_is_recreated() {
    let mut resources = modeled_party_resources();
    let handle = resources.resolve(1, ResourceKind::Model).unwrap();
    let body = resources.models.get_mut(&handle).unwrap();
    body.names = vec!["body".into(), "obj_nuno01".into(), "accessory".into()];
    body.hidden_nodes.insert(2);
    let world = world_with_player(&resources, handle, [0.; 3]);
    scene! {
        from world, resources;
        main: SelectPartyMember(1), YieldCommand(0, 1), SetEventBit(29), SelectPartyMember(1);
        check e;
        now: e.actor(1).appearance.hidden_nodes => [2].into();
        after(1): e.actor(1).appearance.hidden_nodes => [1, 2].into();
    }
}

#[test]
fn recreated_player_keeps_the_default_pose_until_its_idle_handler_runs() {
    use animation::slot;
    let mut resources = modeled_party_resources();
    let handle = resources.resolve(1, ResourceKind::Model).unwrap();
    resources.models.get_mut(&handle).unwrap().clips =
        model([slot::IDLE, slot::EVENT_IDLE], 100).clips;
    let world = world_with_player(&resources, handle, [0.; 3]);
    let mut events = scene! { from world, resources; main: SelectPartyMember(1); };
    assert_eq!(events.animation(1).slot, slot::IDLE);
    events.after(20);
    let actor = events.actor(1);
    let animation = actor.animation.as_ref().unwrap();
    assert_eq!(animation.slot, slot::EVENT_IDLE);
    assert!(animation.sample(events.tick(), 0, 100.) > 0.);
    assert!(!actor.scripted_animation);
}

#[test]
fn confirmed_polygons_preserve_their_coordinates_and_transition_hints() {
    let events = scene! {
        main: CreateConfirmedTriangleTrigger(42, 18, 0, 243, 0, 0, 10, 100, 0, 20, 0, 100, 30, 200),
            CreateConfirmedAreaTrigger(
                43, 19, 1, 247, 0, 0, 0, 100, 0, 0, 100, 100, 0, 0, 100, 0, 300
            );
    };
    let triggers = &events.world.triggers;
    assert!(matches!(
        triggers[0].shape,
        TriggerShape::Triangle([[0., 0., 10.], [100., 0., 20.], [0., 100., 30.]])
    ));
    assert_eq!(triggers[0].transition, Some([18, 0, 243]));
    assert_eq!(triggers[0].height, 200.);
    assert!(matches!(triggers[1].shape, TriggerShape::Quad(_)));
    assert_eq!(triggers[1].transition, Some([19, 1, 247]));
    assert_eq!(triggers[1].height, 300.);
}

#[test]
fn a_full_trigger_table_keeps_running_and_accepts_new_triggers_after_removal() {
    let mut code = Vec::new();
    for _ in 0..199 {
        native(
            &mut code,
            Call::CreateCircleTrigger,
            &[6001, 0, 0, 0, 300, 200],
        );
    }
    code.extend(commands![
        CreateCircleTrigger(6002, 10, 0, 0, 40, 80),
        CreateCircleTrigger(6003, 20, 0, 0, 40, 80),
        RemoveTouchTriggers(6001),
        CreateCircleTrigger(6004, 30, 0, 0, 40, 80),
    ]);
    let events = run_main(&code, Default::default(), Default::default());
    let keys: Vec<_> = events
        .world
        .triggers
        .iter()
        .map(|trigger| trigger.key)
        .collect();
    assert_eq!(keys, [6002, 6004]);
}

#[test]
fn touch_metadata_updates_the_first_touch_shape_without_changing_activation() {
    let events = scene! {
        main: CreateConfirmedLineTrigger(42, 18, 0, 330, 0, 0, 0, 10, 10, 0, 200),
            CreateAreaTrigger(42, 0, 0, 0, 10, 0, 0, 10, 10, 0, 0, 10, 0, 200),
            CreateTouchLineTrigger(42, 0, 0, 0, 10, 10, 0, 200),
            CreateTouchLineTrigger(43, 0, 0, 0, 10, 10, 0, 200),
            SetTouchTriggerMetadata(42, 0x10002, -1, -2),
            SetTouchTriggerMetadata(43, 0, 1, 337),
            SetTouchTriggerMetadata(99, 1, 2, 3);
    };
    let triggers = &events.world.triggers;
    assert_eq!(triggers[0].transition, Some([18, 0, 330]));
    assert_eq!(triggers[0].touch_metadata, [0; 3]);
    assert_eq!(triggers[1].touch_metadata, [2, 65535, u32::MAX - 1]);
    assert_eq!(triggers[2].touch_metadata, [0; 3]);
    assert_eq!(triggers[3].touch_metadata, [0, 1, 337]);
    assert!(
        triggers[1..]
            .iter()
            .all(|trigger| trigger.transition.is_none())
    );
}

#[test]
fn repeated_emote_ids_keep_independent_targets_lifetimes_and_draw_slots() {
    // Lloyd, Colette, Genis and Raine react together during Koton's conversation.
    let mut setup = Vec::new();
    for actor in 1..=4 {
        native(
            &mut setup,
            Call::SpawnActor,
            &[-100, 0, 0, 0, 5, actor, 0, actor],
        );
    }
    // Repeating the target also allocates a new object.
    native(&mut setup, Call::SpawnActor, &[-100, 0, 0, 0, 8, 4, 0, -1]);
    setup.push(0x20ff);
    let change = commands![SpawnActor(-101, 0, 0, 0, 6, 1, 0, -1)];
    let mut world = controlled_world();
    for actor in 1..=4 {
        world.insert_actor(actor, Actor::new(actor as u32, [0.; 3]));
    }
    let mut events = runtime(program(&setup, &change), Default::default(), world);
    assert_eq!(events.world.emotes.len(), 5);
    for instance in 0..4 {
        let emote = &events.world.emotes[&instance];
        assert_eq!(emote.id, -100);
        assert_eq!(emote.actor, instance as i32 + 1);
        assert_eq!(emote.kind, emote::Kind::Exclamation);
    }
    assert_eq!(events.world.emotes[&4].kind, emote::Kind::LightBulb);
    assert!(!events.after(2).world.emotes.contains_key(&0));
    assert_eq!(events.confirm(1).world.emotes[&0].id, -101);
    assert_eq!(events.world.emotes[&4].kind, emote::Kind::LightBulb);
    assert_eq!(events.after(2).world.emotes.len(), 2);
}

#[test]
fn full_emote_pool_ignores_spawns_and_despawn_clears_repeated_ids() {
    let mut setup = Vec::new();
    for _ in 0..200 {
        native(&mut setup, Call::SpawnActor, &[-100, 0, 0, 0, 5, 1, 0, -1]);
    }
    native(&mut setup, Call::SpawnActor, &[-100, 0, 0, 0, 6, 1, 0, -1]);
    setup.push(0x20ff);
    let change = commands![DespawnActor(-100), SpawnActor(-101, 0, 0, 0, 6, 1, 0, -1)];
    let mut world = controlled_world();
    world.insert_actor(1, Actor::new(1, [0.; 3]));
    let mut events = runtime(program(&setup, &change), Default::default(), world);
    checkpoints! { events;
        now: events.world.emotes.len() => 200,
            events.world.emotes.values().all(|emote| emote.kind == emote::Kind::Exclamation);
        confirm(1): events.world.emotes.len() => 1, events.world.emotes[&0].id => -101;
    }
}

#[test]
fn emotes_resolve_the_current_party_leader_alias() {
    let mut world = actor_world(7, 7);
    world.controlled_actor = 7;
    scene! {
        from world, Default::default();
        main: SpawnActor(-100, 0, 0, 0, 10, resonance_events::CONTROLLED_ACTOR, 0, 30);
        check e;
        now: e.world.emotes[&0].actor => 7;
        after(30): e.world.emotes.contains_key(&0);
        after(1): !e.world.emotes.contains_key(&0);
    }
}

#[test]
fn wandering_pauses_for_conversation_and_yields_to_scripted_motion() {
    use animation::slot;
    let setup = commands![SpawnActor(42, 100, 200, 0, 0, 5, 2, 3)];
    let resources = bound_model(5, 5, model([slot::IDLE, slot::WALK], 100));
    let mut world = controlled_world();
    world.field_camera = Some(Default::default());
    let conversation = commands![YieldCommand(0, 60)];
    let mut events = runtime(program_kind(&setup, &conversation, 0), resources, world);
    events.until(360, |e| e.actor(42).position != [100., 200., 0.]);
    let position = events.actor(42).position;
    assert_ne!(position, [100., 200., 0.]);
    events.world.input_enabled = false;
    assert_eq!(events.after(20).actor(42).position, position);
    events.world.input_enabled = true;
    assert!(events.interact(42).unwrap());
    events
        .actor_mut(42)
        .autonomy
        .as_mut()
        .unwrap()
        .begin_conversation();
    assert_eq!(events.after(30).actor(42).position, position);
    // Scripted destinations remain usable while the conversation owns input.
    let destination = [position[0] + 100., position[1], position[2]];
    events.actor_mut(42).motion = Some(ActorMotion {
        target: destination,
        speed: 20.,
    });
    assert_eq!(events.after(6).actor(42).position, destination);
    events.until(360, |e| {
        e.player_has_control() && e.actor(42).position != destination
    });
    assert!(events.player_has_control());
    assert_ne!(events.actor(42).position, destination);
}

#[test]
fn item_notice_reusing_a_choice_window_does_not_inherit_its_cursor() {
    let mut world = GameWorld::default();
    let message = |text: &str| dialogue::ResolvedMessage {
        tokens: vec![dialogue::TextToken::Text { text: text.into() }],
    };
    let (notice, _) = world.show_choice_notice(message("Yes\nNo"), 0, 1).unwrap();
    world.choices[&0]
        .finish(dialogue::ChoiceExit::Confirm)
        .unwrap();
    notice.complete(None).unwrap();
    let received = world
        .show_notice(message("Received Apple Gel."), dialogue::flags::INSTANT)
        .unwrap();
    assert!(
        world.choices.is_empty(),
        "the preceding selection cursor leaked into the item notice"
    );
    assert!(received.is_pending());
    received.complete(None).unwrap();
    world.show_choice_notice(message("Yes\nNo"), 0, 1).unwrap();
    assert!(world.choices[&0].operation.is_pending());
}

fn blinking_models(ids: &[u32]) -> ResourceLibrary {
    let model = ModelResource {
        has_eyes: true,
        ..Default::default()
    };
    ResourceLibrary {
        blink: Some(resonance_content::effect::BlinkCycle {
            frames: vec![0, 1, 2, 0, 0],
        }),
        models: ids.iter().map(|&id| (id, model.clone())).collect(),
        ..Default::default()
    }
}

#[test]
fn colette_recovers_her_expression_and_blinking_after_the_story_override() {
    use resonance_content::appearance::ANGEL_PROGRESS;
    for mode in [0, 1, 6] {
        let mut world = field_world();
        let mut colette = Actor::new(70, [0.; 3]);
        colette.character = Some(menu_source::character(2));
        colette.native_resource = Some(resonance_content::appearance::costume_resource(2, 3));
        let mut lloyd = Actor::new(71, [0.; 3]);
        lloyd.native_resource = Some(1);
        world.insert_actor(2002, colette);
        world.insert_actor(2001, lloyd);
        let mut setup = Vec::new();
        native(&mut setup, Call::SetActorFace, &[2002, mode]);
        native(&mut setup, Call::SetActorFace, &[2001, 6]);
        for progress in [999, 1000, 1999, 2000] {
            native(&mut setup, Call::YieldCommand, &[0, 1]);
            setup.extend([0x1200, ANGEL_PROGRESS, 0x0200, progress, 0, 0x3010, 0x3000]);
            if progress == 1000 {
                native(&mut setup, Call::SetEventBit, &[24]);
                native(&mut setup, Call::SetEventBit, &[29]);
            }
        }
        setup.push(0x20ff);
        let blinking = blinking_models(&[71, 70]);
        let mut resources = ResourceLibrary {
            models: blinking.models,
            blink: blinking.blink,
            ..modeled_party_resources()
        };
        resources.blink.as_mut().unwrap().frames = vec![1, 2];
        resources.models.get_mut(&71).unwrap().names = vec!["obj_nuno01".into()];
        let mut events = run_main(&setup, resources, world);
        let mut seed = events.world.random_state;
        let mut last_frame = 0;
        for (tick, progress) in [999, 1000, 1999, 2000, 2000].into_iter().enumerate() {
            assert_eq!(events.after(1).scalar(ANGEL_PROGRESS), progress);
            let colette = events.actor(2002);
            let frame = events.eye_frame(colette).unwrap();
            let blink = mode == 1 && !(1000..2000).contains(&progress);
            assert_eq!(colette.appearance.eyes.is_some(), blink);
            if mode == 1 && matches!(tick, 0 | 3) {
                libc_random(&mut seed);
            }
            assert_eq!(events.world.random_state, seed);
            match tick {
                1 => assert_eq!(frame, last_frame),
                2 | 3 => assert_eq!(frame, 15),
                _ if blink => assert_eq!(frame, colette.appearance.eyes.unwrap().frame),
                _ => assert_eq!(frame, if mode == 0 { 0 } else { 4 }),
            }
            last_frame = frame;
            assert_eq!(
                colette.appearance.costume_frame,
                if tick == 0 { 3 } else { 0 }
            );
            assert_eq!(
                colette.field_model_pose().costume_frame,
                if tick < 2 { 3 } else { 0 }
            );
            let lloyd = events.world.field_model_actor(2001).unwrap();
            checkpoints! { events;
                now: events.eye_frame(lloyd).unwrap() => 4,
                    lloyd.appearance.hidden_nodes.contains(&0) => tick >= 2,
                    events.actor(2001).appearance.hidden_nodes.contains(&0) => tick >= 1;
            }
        }
    }
}

#[test]
fn scripted_eye_modes_enable_blinking_or_a_fixed_expression() {
    let mut world = GameWorld::default();
    world.controlled_actor = 1;
    world.actors.insert(1, Actor::new(1, [0.; 3]));
    for mode in [1, 0, 6, 1, 1] {
        let mut events = scene! {
            from world, blinking_models(&[1]);
            main: SetActorFace(999_999, mode);
        };
        assert!(events.actor(1).appearance.eyes.is_none());
        let mut frames = Vec::new();
        for _ in 0..10 {
            events.after(1);
            let face = &events.actor(1).appearance;
            if mode == 1 {
                frames.push(face.eyes.unwrap().frame);
            } else {
                assert!(face.eyes.is_none());
                assert!(matches!(
                    (mode, face.face),
                    (0, Face::Disabled) | (6, Face::Frame(4))
                ));
            }
        }
        if mode == 1 {
            assert!(frames.contains(&1) && frames.contains(&2));
        }
        world = events.world;
    }
}

#[test]
fn field_model_keeps_its_sampled_pose_through_script_changes() {
    let world = field_world();
    let seed = world.random_state;
    let mut resources = ResourceLibrary {
        bindings: [(5, (ResourceKind::Model, 5))].into(),
        ..blinking_models(&[5])
    };
    resources.models.get_mut(&5).unwrap().clips = model([12, 24], 30).clips;
    let mut events = scene! {
        from world, resources;
        main: YieldCommand(0, 1),
            SpawnActor(5, 0, 0, 0, 0, 5, 0, 0),
            ConfigureActorAnimation(5, -1, 12, 0, 2),
            SetActorFace(5, 13),
            SetActorMouth(5, 8), YieldCommand(0, 1),
            SetActorPosition(5, 80, 20, 0),
            SetActorProperty(5, 1, 100),
            SetActorProperty(5, 12, 1),
            SetActorProperty(5, 8, 95),
            SetActorProperty(5, 47, 14),
            SetActorProperty(5, 51, 64),
            SetActorProperty(5, 16, 3),
            SetActorProperty(5, 68, 1),
            ConfigureActorAnimation(5, -1, 24, 0, 2),
            SetActorFace(5, 8),
            SetActorMouth(5, 0), YieldCommand(0, 1),
            SetActorFace(5, 1);
    };
    assert_eq!(
        events.after(1).world.random_state,
        seed,
        "fixed eyes started a blink on spawn"
    );
    events.after(1);
    let sheena = events.actor(5);
    let pose = sheena.field_model_pose();
    checkpoints! { events;
        now: (sheena.radius, pose.shadow_radius) => (14., 42.), sheena.position => [100., 20., 0.],
            pose.position => [0.; 3], pose.visible(),
            (pose.opacity, pose.texture_variant) => (255, 0), pose.texture_variant_offset(2) => 0.,
            sheena.field_model_animation().unwrap().slot => 12,
            events.eye_frame(sheena).unwrap() => 11, matches!(pose.mouth, Some(Face::Frame(6)));
    }
    events.after(1);
    let sheena = events.actor(5);
    let pose = sheena.field_model_pose();
    checkpoints! { events;
        now: pose.shadow_radius => 14., pose.position => sheena.position, !pose.visible(),
            (pose.opacity, pose.texture_variant, pose.shadow_alpha) => (95, 3, 64),
            pose.texture_variant_offset(2) => 0.75,
            sheena.field_model_animation().unwrap().slot => 24,
            events.eye_frame(sheena).unwrap() => 6, matches!(pose.mouth, Some(Face::Disabled));
    }
    assert!(
        sheena.appearance.eyes.is_some(),
        "blink starts on its script tick"
    );
}

#[test]
fn capture_isolation_preserves_the_field_poses_held_during_a_movie() {
    let mut world = field_world();
    for id in [1, 2] {
        world.insert_actor(id, Actor::new(1, [0.; 3]));
    }
    let resources = ResourceLibrary {
        models: [(1, named_model(["node"]))].into(),
        ..scene_resources()
    };
    let mut events = scene! {
        from world, resources;
        main: YieldCommand(0, 1),
            SetActorProperty(1, 1, 30),
            SetActorProperty(2, 1, 30),
            // Hiding a node retains actor 2's model for the pending presentation.
            SetActorNodeVisibility(2, 0, 0),
            SetActorProperty(1, 8, 0),
            PlayMovieBlocking(8);
    };
    events.after(1);
    let tick = events.tick();
    for visible in [&[][..], &[1, 2]] {
        events.world.isolate_field_models(visible);
        assert_eq!(events.after(1).tick(), tick);
        for id in [1, 2] {
            let actor = events.world.field_model_actor(id).unwrap();
            let sample = actor.field_model_pose();
            assert_eq!(sample.position, [0.; 3]);
            assert_eq!(sample.visible(), visible.contains(&id));
            assert!(!sample.casts_shadow);
            assert_eq!(events.actor(id).position[0], 30.);
        }
    }
}

#[test]
fn camera_target_accepts_the_controlled_actor_alias() {
    let mut world = GameWorld::default();
    world.controlled_actor = 1;
    world.field_camera = Some(Default::default());
    let camera = world.field_camera.as_mut().unwrap().current_mut();
    camera.position_bounds = [[-50., 50.]; 3];
    camera.target_bounds = [[-75., 75.]; 3];
    world.actors.insert(1, Actor::new(1, [0.; 3]));
    world.actors.insert(20, Actor::new(20, [100.; 3]));
    let events = scene! {
        from world, Default::default();
        main: SetCameraTargetActor(20), SetCameraTargetActor(999_999), ResetCameraBounds();
    };
    assert_eq!(events.camera().current().actor, 1);
    let camera = events.camera().current();
    assert_eq!(camera.position_bounds, [[-100000., 100000.]; 3]);
    assert_eq!(camera.target_bounds, camera.position_bounds);
}

#[test]
fn location_caption_expires_without_retaining_an_unrenderable_actor() {
    let id = 999_989;
    let mut resources = ResourceLibrary::default();
    resources
        .bindings
        .insert(-1179647, (ResourceKind::Overlay, 77));
    let mut events = scene! {
        from Default::default(), resources;
        main: CreateOverlay(id, -1179647, 320, 240, -1, -1, 0, 255, 255, 255, 255, 1, 190);
    };
    for tick in 1..254 {
        events.after(1);
        let overlay = &events.world.overlays[&id];
        assert_eq!(
            overlay.alpha(tick),
            if tick <= 190 {
                255
            } else {
                (255 - (tick - 190) * 4) as u8
            }
        );
    }
    assert!(events.after(1).world.overlays.is_empty());
    assert!(!events.has_actor(id));
}

#[test]
fn absent_background_events_return_zero_without_running_other_event_kinds() {
    for key in [42, 99] {
        let mut main = vec![0x1200, 0x100];
        native(&mut main, Call::SpawnEvent, &[key]);
        main.extend([0x3010, 0x3000]);
        native(&mut main, Call::ControlEvent, &[0, 51]);
        native(&mut main, Call::ReleaseEvent, &[0]);
        native(&mut main, Call::SetEventBit, &[7]);
        main.push(0x20ff);
        let child = commands![SetEventBit(42)];
        let mut events = runtime(
            program_kind(&main, &child, 1),
            Default::default(),
            controlled_world(),
        );
        checkpoints! { events;
            now: events.scalar(0x100) => 0, events.flag(7), !events.flag(42),
                events.active_instances() => 0, events.trigger(42, false).unwrap();
            after(1): events.flag(42);
        }
    }
}

#[test]
fn free_control_allows_the_field_supervisor_and_ambient_scripts() {
    let world = controlled_world();
    let mut events = scene! {
        from world, Default::default();
        main: SpawnEvent(42), YieldCommand(0, 3);
        event: YieldCommand(0, 10);
    };
    checkpoints! { events;
        now: events.player_has_control();
        after(4): events.active_instances() => 1, events.player_has_control();
    }
    events.world.input_enabled = false;
    assert!(!events.player_has_control());
}

#[test]
fn background_initialization_runs_before_player_control_is_released() {
    scene! {
        main: SpawnEvent(42), ControlEvent(2, 51);
        event: SetEventBit(42);
        check e;
        now: !e.world.input_enabled;
        after(1): e.flag(42);
    }
}

#[test]
fn background_event_controls_suspend_its_wait_without_stopping_the_foreground() {
    for (pause, resume) in [(1, 0), (51, 50)] {
        let mut world = GameWorld::default();
        world.mapped_input_disabled = true;
        let mut events = scene! {
            from world, Default::default();
            main: SpawnEvent(42), YieldCommand(0, 1),
                ControlEvent(2, pause), YieldCommand(0, 3),
                ControlEvent(2, resume);
            event: YieldCommand(0, 4), SetEventBit(42);
        };
        for _ in 1..7 {
            assert!(!events.after(1).flag(42));
        }
        assert!(events.after(1).flag(42));
        assert_eq!(events.active_instances(), 0);
    }
}

#[test]
fn line_events_use_their_registry_and_finish_once() {
    for confirmed in [false, true] {
        let child = commands![
            DisableMappedInput(),
            YieldCommand(0, 3),
            EnableMappedInput(),
        ];
        let world = controlled_world();
        let mut events = runtime(
            program_kind(&[0x20ff], &child, if confirmed { 2 } else { 1 }),
            Default::default(),
            world,
        );
        checkpoints! { events;
            now: !events.trigger(42, !confirmed).unwrap(), events.trigger(42, confirmed).unwrap(),
                !events.trigger(42, confirmed).unwrap(), events.world.input_enabled,
                !events.player_has_control();
            after(1): !events.world.input_enabled;
            after(4): events.world.input_enabled, events.active_instances() => 0,
                events.player_has_control();
        }
    }
}
#[test]
fn a_guarded_line_event_does_not_take_control_or_restart_walking() {
    let world = walking_player(100.);
    let mut events = runtime(
        program_kind(&[0x20ff], &[0x20ff], 1),
        Default::default(),
        world,
    );
    checkpoints! { events;
        now: events.trigger(42, false).unwrap(), events.world.input_enabled,
            events.actor(1).motion.is_some();
        after(1): events.actor(1).position => [4., 0., 0.], events.world.input_enabled,
            events.active_instances() => 0;
    }
}

#[test]
fn locomotion_changes_gait_and_preserves_phase_when_speed_changes() {
    let set_speed = |events: &mut EventRuntime, speed| {
        events.actor_mut(1).motion.as_mut().unwrap().speed = speed;
    };
    let resources = model_resources(1, model([12, 36, 40, 120], 80));
    let mut events = scene! { from walking_player(10000.), resources; };
    events.after(10);
    let walk = events.animation(1);
    assert_eq!(walk.slot, animation::slot::WALK);
    assert!(walk.sample(events.tick(), 0, 80.) > 0.);
    let tick = events.tick();
    let previous = events.animation(1).sample(tick + 1, 0, 80.);
    set_speed(&mut events, 2.);
    events.after(1);
    let a = events.animation(1);
    assert_eq!(a.start_tick, 1);
    assert_eq!(a.rate, 1.2);
    assert_eq!(a.sample(events.tick(), 0, 80.), previous);
    set_speed(&mut events, 8.);
    events.after(1);
    let a = events.animation(1);
    assert_eq!((a.slot, a.rate, a.blend_ticks), (40, 8. / 7.75, 2));
    events.world.input_enabled = false;
    set_speed(&mut events, 6.);
    let mut npc = Actor::new(1, [0.; 3]);
    npc.motion = events.actor(1).motion.clone();
    events.world.actors.insert(2, npc);
    events.after(1);
    for (id, slot) in [(1, 120), (2, 36)] {
        let a = events.animation(id);
        assert_eq!((a.slot, a.rate, a.blend_ticks), (slot, 1., 8));
    }
    let actor = events.actor_mut(1);
    actor.motion.as_mut().unwrap().target = actor.position;
    events.after(1);
    checkpoints! { events;
        now: events.actor(1).motion.is_none(), events.animation(1).slot => 120;
        after(1): events.animation(1).slot => 12;
    }
}

#[test]
fn rotation_lock_retains_the_displayed_pose_while_script_angles_change() {
    let mut actor = Actor::new(1, [0.; 3]);
    actor.tilt = [12, -8];
    let world = raw_actor_world(1, actor);
    let mut events = scene! {
        from world, Default::default();
        main: SetActorProperty(1, 35, 20),
            SetActorOrientation(1, 2, 180),
            SetActorProperty(1, 7, 1),
            SetActorProperty(1, 35, 60),
            SetActorProperty(1, 36, -30), GetActorProperty(1, 35), YieldCommand(0, 1),
            MoveActorRelative(1, 0, -8, 4, 1),
            MoveActorRelative(1, 0, -4, 4, 0), YieldCommand(0, 1),
            SetActorProperty(1, 7, 0);
    };
    assert_eq!(events.result(), 60);
    for _ in 0..2 {
        assert_eq!(events.actor(1).model_heading(), 0.);
        assert_eq!(events.actor(1).tilt_degrees(), [12., -8.]);
        events.after(1);
    }
    checkpoints! { events;
        now: events.actor(1).heading_lock => 0, events.actor(1).model_heading() => 0.,
            events.actor(1).tilt_degrees() => [12., -8.];
        after(1): events.actor(1).model_heading() => 180.,
            events.actor(1).tilt_degrees() => [60., -30.];
    }
}

#[test]
fn backwards_movement_keeps_the_pose_until_arrival_then_allows_turns() {
    for (grounded, scene_locked) in [(true, false), (true, true), (false, false), (false, true)] {
        let mut actor = Actor::new(1, [0.; 3]);
        actor.face(90.);
        actor.grounded = grounded;
        let world = raw_actor_world(1, actor);
        let mut events = scene! {
            from world, Default::default();
            main: SetActorOrientation(1, 2, 180),
                MoveActorRelative(1, 0, 20, 4, 1), YieldCommand(0, 1),
                SetActorProperty(1, 7, 1),
                SetActorProperty(1, 7, i32::from(scene_locked)),
                SetActorProperty(1, 35, 40),
                MoveActorRelative(1, 0, 0, 0, 0),
                MoveActor(1, 0, -8, 0, 4), YieldCommand(4, 1),
                SetActorHeading(1, 120), YieldCommand(0, 10),
                SetActorProperty(1, 7, 0);
        };
        for _ in 0..3 {
            let actor = events.actor(1);
            assert_eq!(actor.model_heading(), 90.);
            assert_eq!(actor.tilt_degrees(), [0., 0.]);
            events.after(1);
        }
        let actor = events.actor(1);
        checkpoints! { events;
            now: actor.motion.is_none(), actor.position => [0., -8., 0.], actor.heading => 90.,
                actor.tilt => [if grounded { 40 } else { 0 }, 0],
                actor.tilt_degrees() => [if grounded && !scene_locked { 40. } else { 0. }, 0.];
            after(8): events.actor(1).model_heading() => if scene_locked { 90. } else { 120. };
        }
        events.after(8);
        let actor = events.actor(1);
        assert_eq!(actor.model_heading(), 120.);
        assert_eq!(actor.tilt_degrees(), actor.tilt.map(|angle| angle as f32));
    }
}

#[test]
fn relative_placements_use_the_displayed_heading_until_the_next_actor_update() {
    for turn in [
        (Call::SetActorOrientation, [1, 2, 90]),
        (Call::SetActorOrientation, [1, 3, -180]),
        (Call::SetActorProperty, [1, 37, 90]),
    ] {
        for offset in [
            (Call::ReadActorOffset, &[2000, 1, -90, 71, 0][..]),
            (
                Call::ReadActorLocalOffset,
                &[3000, 1, -90, 0, -71, 0, 0, 0, 0][..],
            ),
        ] {
            let mut actor = Actor::new(1, [100., 200., 0.]);
            actor.face(270.);
            let world = raw_actor_world(1, actor);
            let code = script(&[
                (turn.0, &turn.1),
                offset,
                (Call::ReadResultRegister, &[1]),
                (Call::YieldCommand, &[0, 1]),
                offset,
                (Call::ReadResultRegister, &[1]),
            ]);
            let mut events = run_main(&code, Default::default(), world);
            let actor = events.actor(1);
            checkpoints! { events;
                now: (actor.heading, actor.model_heading()) => (90., 270.), events.result() => 271;
                after(2): events.actor(1).model_heading() => 90., events.result() => 129;
            }
        }
    }
}

#[test]
fn walking_faces_its_destination_without_changing_the_path() {
    let start = [0.; 3];
    let target: [f32; 3] = [25., 100., 0.];
    let mut actor = Actor::new(4, start);
    actor.face(180.);
    actor.motion = Some(ActorMotion { target, speed: 2. });
    let mut events = scene! { from raw_actor_world(4, actor), Default::default(); };
    events.after(10);
    let actor = events.actor(4);
    let desired = target[0].atan2(-target[1]).to_degrees().rem_euclid(360.);
    assert!((actor.heading - desired).abs() < 0.001);
    assert!(actor.position[0].hypot(actor.position[1]) > 0.);
    assert!((actor.position[0] * target[1] - actor.position[1] * target[0]).abs() < 0.001);

    events.world.current_field =
        Some(resonance_content::field::document::Key::new("fields/test").unwrap());
    events.world.controlled_actor = 4;
    events.world.input_enabled = true;
    for (start, requested, heading, target) in [
        (1., 39.9, 39., 39.), // Entering the target sector finishes the turn.
        (1., 359., 359., 359.),
        (0., 180., -20., 180.),
    ] {
        let actor = events.actor_mut(4);
        actor.motion = None;
        actor.face(start);
        actor.target_heading = requested;
        events.after(1);
        let actor = events.actor(4);
        assert_eq!((actor.heading, actor.target_heading), (heading, target));
    }
}

#[test]
fn dialogue_waits_for_the_speaker_to_turn_and_releases_them_after_dismissal() {
    let code = commands![
        ConfigureDialogue(1, 64, -1, 1, 0, 0, 0, 0),
        MoveActor(2, 20, 0, 0, 1),
        // A fixed screen window can name a speaker without taking over their movement.
        ConfigureDialogue(2, 64, -10, 2, 0, 0, 0, 0),
        ConfigureActorAnimation(2, -1, 12, 0, 1),
        SetActorHeading(2, 351),
        ConfigureDialogue(0, 64, -1, 2, 0, 0, 0, 0),
        YieldCommand(3, 8),
        SetEventBit(123),
        YieldCommand(2, 20),
        SetActorHeading(2, 180),
    ];
    let mut actor = Actor::new(2, [0.; 3]);
    actor.face(180.);
    actor.autonomy = Some(Autonomy::new(Behavior::Wander, 1., actor.position));
    let mut world = raw_actor_world(2, actor);
    let mut lloyd = Actor::new(1, [0.; 3]);
    lloyd.face(180.);
    world.actors.insert(1, lloyd);
    let resources = model_resources(2, model([12], 20));
    let program = program_with_dialogue(&code, &[0x20ff], 2, 42, r#"empty = j"\0";"#);
    let mut events = runtime(program, resources, world);
    assert_eq!(events.actor(2).position, [1., 0., 0.]);
    assert!(events.actor(2).motion.is_none());
    // An already-facing speaker needs no extra update before its window can open.
    assert_eq!(events.world.dialogue[&1].opening_actor, None);
    assert_eq!(events.dialogue().opening_actor, Some(2));
    assert!(!events.after(1).flag(123));
    events.until(120, |e| e.dialogue().opening_actor.is_none());
    assert!(events.actor(2).autonomy.unwrap().conversing);
    assert_eq!(events.actor(2).position, [1., 0., 0.]);
    assert_eq!(events.actor(2).heading, 351.);
    assert_eq!(events.dialogue().opening_actor, None);
    events.dialogue().operation.advance(1).unwrap();
    assert!(events.after(2).flag(123));
    assert_eq!(events.actor(2).target_heading, 351.);
    events.dialogue().operation.complete(None).unwrap();
    events.until(120, |e| e.actor(2).heading == 180.);
    assert_eq!(events.actor(2).heading, 180.);
    assert!(!events.actor(2).autonomy.unwrap().conversing);
}
#[test]
fn event_control_selects_the_leaders_idle_without_overriding_other_actors() {
    for has_event_idle in [false, true] {
        let slots = [12, 60].into_iter().chain(has_event_idle.then_some(116));
        let resources = model_resources(3, model(slots, 60));
        let mut world = controlled_world();
        world.controlled_actor = 3;
        world.actors.insert(3, Actor::new(3, [0.; 3]));
        let mut bystander = Actor::new(3, [20., 0., 0.]);
        bystander.idle_animation = 60;
        world.actors.insert(42, bystander);
        let mut events = scene! { from world, resources; };
        assert_eq!(events.after(1).animation(3).slot, 12);
        events.world.input_enabled = false;
        assert_eq!(
            events.after(1).animation(3).slot,
            if has_event_idle { 116 } else { 12 }
        );
        assert_eq!(events.animation(42).slot, 60);
        // Authored event animation always wins over automatic idle selection.
        let actor = events.actor_mut(3);
        actor.scripted_animation = true;
        actor.animation.as_mut().unwrap().slot = 60;
        assert_eq!(events.after(1).animation(3).slot, 60);
        events.actor_mut(3).scripted_animation = false;
        events.world.input_enabled = true;
        assert_eq!(events.after(1).animation(3).slot, 12);
    }
}

#[test]
fn loaded_motion_and_party_model_keep_their_own_resource_namespaces() {
    use animation::AnimationSource;
    let mut resources = ResourceLibrary::default();
    for kind in [
        ResourceKind::Camera,
        ResourceKind::Overlay,
        ResourceKind::UnboundGeometry,
    ] {
        resources.bindings.insert(46, (kind, 46));
        assert_eq!(resources.request(46), Ok((kind, 46)));
    }
    resources.bindings.insert(46, (ResourceKind::Model, 46));
    assert!(resources.request(46).is_err());
    resources.models.insert(8, model([12], 20));
    resources.bindings.insert(8, (ResourceKind::Model, 8));
    resources.animations.insert(8, model([12], 60).clips);
    let mut world = GameWorld::default();
    for id in [80, 81] {
        world.actors.insert(id, Actor::new(8, [0.; 3]));
    }
    let events = scene! {
        from world, resources;
        main: ResolveScriptResource(8),
            ConfigureActorAnimation(80, 8, 12, 0, 8),
            ConfigureActorAnimation(81, 0xffff0000_u32 as i32, 12, 0, 8);
    };
    for (id, source, duration) in [
        (80, AnimationSource::Model, 20),
        (81, AnimationSource::Resource, 60),
    ] {
        let animation = events.animation(id);
        assert_eq!((animation.resource, animation.source), (8, source));
        assert_eq!(animation.duration_ticks, duration);
    }
}

#[test]
fn duplicate_spawns_keep_the_first_script_binding_until_despawn() {
    for id in [80, 90025] {
        let resources = ResourceLibrary {
            bindings: [(1, (ResourceKind::Model, 1)), (2, (ResourceKind::Model, 2))].into(),
            models: [(1, model([12], 20)), (2, model([12], 30))].into(),
            ..Default::default()
        };
        let mut events = scene! {
            from controlled_world(), resources;
            main: SpawnActor(id, 10, 20, 30, 0, 1, 0, 0),
                SpawnActor(id, 40, 50, 60, 0, 2, 0, 0),
                SetActorPosition(id, 100, 200, 300);
            event: DespawnActor(id),
                SpawnActor(id, 70, 80, 90, 0, 2, 0, 0),
                SetActorPosition(id, 400, 500, 600);
        };
        let first = events.actor(id);
        assert_eq!(first.resource, Some(1));
        assert_eq!(first.position, [100., 200., 300.]);
        let instance = first.instance;
        let (&key, duplicate) = events
            .world
            .actors
            .iter()
            .find(|(key, _)| **key != id)
            .unwrap();
        // Presentation (mouth animation) addresses every instance of the script actor.
        checkpoints! { events;
            now: events.world.scene_actor_ids(id).collect::<Vec<_>>() => [id, key],
                duplicate.resource => Some(2), duplicate.position => [40., 50., 60.];
        }
        assert_ne!(instance, duplicate.instance);
        assert_eq!(events.world.actors.len(), 2);
        assert_eq!(events.confirm(2).world.actors.len(), 1);
        assert_eq!(events.world.scene_actor_ids(id).collect::<Vec<_>>(), [id]);
        let replacement = events.actor(id);
        assert_eq!(replacement.resource, Some(2));
        assert_eq!(replacement.position, [400., 500., 600.]);
        assert_ne!(replacement.instance, instance);
    }
}

#[test]
fn zero_id_spawns_keep_independent_models_but_cannot_be_addressed() {
    let events = scene! {
        from GameWorld::default(), bound_model(1, 1, model([12], 20));
        main: SpawnActor(0, 10, 20, 30, 0, 0, 0, 0),
            SpawnActor(0, 40, 50, 60, 0, 0, 0, 0),
            SetActorPosition(0, 100, 200, 300),
            DespawnActor(0);
    };
    assert!(!events.has_actor(0));
    assert_eq!(events.world.actors.len(), 2);
    let positions: Vec<_> = events
        .world
        .actor_order()
        .iter()
        .map(|id| {
            let actor = &events.world.actors[id];
            assert_eq!(actor.resource, Some(1));
            actor.position
        })
        .collect();
    assert_eq!(positions, [[10., 20., 30.], [40., 50., 60.]]);
}

#[test]
fn caller_palette_geometry_rejects_actor_instantiation_through_direct_and_loaded_handles() {
    let resource = 0xffee0000_u32;
    for handle in [resource as i32, 0xffff0000_u32 as i32] {
        let mut resources = ResourceLibrary::default();
        resources
            .bindings
            .insert(resource as i32, (ResourceKind::UnboundGeometry, resource));
        let code = commands![
            ResolveScriptResource(resource as i32),
            SpawnActor(80, 0, 0, 0, 0, handle, 0, 0),
        ];
        let error = match EventRuntime::new(program(&code, &[0x20ff]), Arc::new(resources)) {
            Ok(_) => panic!("geometry instantiated without its caller's palette"),
            Err(error) => error,
        };
        assert!(format!("{error:#}").contains("requires caller-supplied textures"));
    }
}

#[test]
fn animation_commands_ignore_removed_actors_before_resolving_their_resources() {
    let events = scene! { main: ConfigureActorAnimation(714, 12345, 80, 1, 8); };
    assert!(events.world.actors.is_empty());
}

#[test]
fn field_animation_commands_step_scripted_movement_and_select_the_last_clip() {
    scene! {
        from actor_world(2, 2), model_resources(2, model([12, 24], 32));
        main: YieldCommand(0, 1),
            MoveActor(2, 100, 0, 0, 4),
            ConfigureActorAnimation(2, -1, 12, 0, 8),
            ConfigureActorAnimation(2, 0, 0, 0, 0),
            ConfigureActorAnimation(2, -1, 24, 0, 8),
            GetActorProperty(2, 1), YieldCommand(0, 2);
        check e;
        after(1): e.result() => 12, e.animation(2).slot => 24;
        after(1): e.actor(2).position => [16., 0., 0.];
    }
}

#[test]
fn animation_release_rebinds_the_same_slot_with_the_requested_blend() {
    let resources = model_resources(2, model([12], 32));
    let world = raw_actor_world(2, Actor::new(2, [0.; 3]));
    let mut events = scene! {
        from world, resources;
        main: YieldCommand(0, 1),
            ConfigureActorAnimation(2, -1, 12, 8, 8),
            ConfigureActorAnimation(2, 0, 0, 3, 0),
            SetActorPosition(2, 100, 200, 0), YieldCommand(0, 1);
    };
    events.after(1);
    let actor = events.actor(2);
    let animation = actor.animation.as_ref().unwrap();
    assert!(!actor.scripted_animation);
    assert!(
        animation.repeat,
        "release must replace the nonrepeating clip"
    );
    assert_eq!(animation.blend_ticks, 3);
    assert_eq!(animation.start_tick, events.tick());
    assert_eq!(actor.position, [100., 200., 0.]);
}

#[test]
fn field_animation_release_and_wait_follow_the_idle_cycle() {
    // Release a finished pose one update before, on, or after selection.
    for (release_tick, outgoing_slot, release_phase, release_slot, idle_blend, wait_ticks) in [
        (60, 12, (Activity::Select, false), 116, 20, 81),
        (61, 12, (Activity::Idle, false), 12, 8, 1),
        (62, 12, (Activity::Idle, true), 116, 20, 81),
        // Ordinary selection keeps the original blend when the idle slot already matches.
        (61, 116, (Activity::Idle, false), 116, 0, 1),
    ] {
        let resources = model_resources(2, model([12, 116], 60));
        let mut world = GameWorld::default();
        world.controlled_actor = 2;
        let mut actor = Actor::new(2, [0.; 3]);
        actor.autonomy = Some(Autonomy {
            activity: Activity::Idle,
            initialized: true,
            remaining: 60,
            ..Autonomy::new(Behavior::Player, 0., actor.position)
        });
        world.actors.insert(2, actor);
        let mut events = scene! {
            from world, resources;
            main: ConfigureActorAnimation(2, -1, outgoing_slot, 0, 8),
                YieldCommand(0, release_tick),
                ConfigureActorAnimation(2, 0, 0, 20, 0), YieldCommand(7, 2),
                SetActorPosition(2, 100, 0, 0);
        };
        assert_eq!(events.actor(2).autonomy.unwrap().remaining, 59);
        events.after(release_tick as u32);
        let actor = events.actor(2);
        let ai = actor.autonomy.unwrap();
        assert_eq!((ai.activity, ai.initialized), release_phase);
        assert!(!actor.scripted_animation);
        assert_eq!(actor.animation.as_ref().unwrap().slot, release_slot);

        // Immediate rebinding adds the requested blend and the full idle clip.
        assert_eq!(events.after(wait_ticks - 1).actor(2).position, [0.; 3]);
        events.after(1);
        let actor = events.actor(2);
        let idle = actor.animation.as_ref().unwrap();
        assert_eq!((idle.slot, idle.blend_ticks), (116, idle_blend));
        assert_eq!(actor.position, [100., 0., 0.]);
    }
}

#[test]
fn battle_animation_loops_from_the_requested_tail_without_changing_field_units() {
    for (battle, loop_start) in [(true, 2000), (false, 10)] {
        let resources = model_resources(17, model([34], 44));
        let mut world = raw_actor_world(17, Actor::new(17, [0.; 3]));
        if battle {
            world.battle_event = Some(battle_event::State::new(45.).unwrap());
        }
        let mut events = scene! {
            from world, resources;
            main: ConfigureActorAnimation(17, -1, 34, 1, 1),
                SetActorAnimationProperty(17, 6, loop_start);
        };
        assert_eq!(events.animation(17).loop_start, 20.);
        events.after(45);
        for _ in 0..100 {
            events.after(1);
            let animation = events.animation(17);
            assert!((20. ..=44.).contains(&animation.sample(events.tick(), 0, 44.)));
        }
    }
}

#[test]
fn eraser_rate_preserves_the_scripted_impact_cue() {
    // Play slot 80 at rate 50, wait 40 updates, then emit the impact cue.
    // The rate advances a quarter source frame per update; immediate binding
    // adds one sample, so impact occurs at frame 10.25.
    let mut resources = scene_resources();
    resources.models.insert(68196, model([80], 70));
    let world = raw_actor_world(100, Actor::new(68196, [0.; 3]));
    let mut events = scene! {
        from world, resources;
        main: ConfigureActorAnimation(100, -1, 80, 1, 8),
            SetActorAnimationProperty(100, 0, 50), evaluate(), YieldCommand(0, 40),
            PlaySound(236, 0, 255, 255),
            CreateEffectObject(0, 180, 80, -635, 140, 0, 0, 0, 0, 10, 75, -1, 0, 0), evaluate();
    };
    assert!(!events.after(39).has_particles());
    assert!(events.audio().is_empty());
    events.after(1);
    let animation = events.animation(100);
    assert!((0. ..70.).contains(&animation.sample(events.tick(), 0, 70.)));
    assert_eq!(events.particles().next().unwrap().born, events.tick() + 1);
    assert_eq!(events.audio().len(), 1);
    sound_at(&events, 0, 236);
}
#[test]
fn particles_retire_before_presenting_negative_size_or_opacity() {
    for (recipe, alpha, fade, growth) in [(0, 255, 0, -200), (0, 10, -6, 0), (27, 10, -6, 0)] {
        let mut setup = Vec::new();
        native(
            &mut setup,
            Call::CreateEffectObject,
            &[recipe, 60, 0, 0, 0, 0, 0, 0, 0, 3, alpha, fade, 0, 0],
        );
        if growth != 0 {
            native(&mut setup, Call::SetEffectProperty, &[1, 135, growth]);
        }
        setup.push(0x20ff);
        let mut events = interactive_effect(&setup, &[0x20ff]);
        checkpoints! { events;
            after(2): events.world.billboards.len() + events.world.refractions.len() => 1;
            after(1): !events.has_particles() && events.world.refractions.is_empty();
        }
    }
}

#[test]
fn reversed_laser_strips_present_their_birth_before_size_retirement() {
    // The room rebuilds these short-lived strips every update. Opposite beam
    // directions use opposite signed dimensions around the same midpoint.
    for (property, width, height) in [(123, -650., 15.), (124, 15., -730.)] {
        let mut events = scene! {
            main: CreateParticle(70, 1, 0, 0, 135, 0, 0, 0, 1, 30, 0, 0, 0),
                SetEffectProperty(1, 123, width as i32),
                SetEffectProperty(1, 124, height as i32),
                SetEffectProperty(1, 144, 0);
        };
        events.after(1);
        let effect = events.particle(1);
        assert_eq!(effect.born, events.tick());
        assert_eq!(
            effect.size,
            [width, height],
            "dimension property {property}"
        );
        assert!(effect.alpha(events.tick()) > 0.);
        assert!(!events.after(1).has_particles());
    }
}

#[test]
fn billboard_angle_is_absolute_and_independent_of_spin_and_growth() {
    for angle in [10000, -4525] {
        let mut events = scene! {
            main: CreateEffectObject(0, 60, 10, 20, 30, 0, 0, 0, 0, 40, 255, 0, 0, 0),
                SetEffectProperty(1, 134, -125),
                SetEffectProperty(1, 135, 250),
                SetEffectProperty(1, 143, 9000),
                SetEffectProperty(1, 143, angle);
        };
        let degrees = angle as f32 / 100.;
        assert_eq!(events.particle(1).rotation, [0., 0., degrees]);
        assert_eq!(events.after(1).particle(1).rotation, [0., 0., degrees]);
        events.after(1);
        let effect = events.particle(1);
        assert_eq!(effect.rotation, [0., 0., degrees - 1.25]);
        assert_eq!(effect.angular_velocity, [0., 0., -1.25]);
        assert_eq!(effect.size, [42.5; 2]);
        assert_eq!(effect.position, [10., 20., 30.]);
    }
}
#[test]
fn script_light_updates_preserve_order_and_default_selector_alias() {
    let events = scene! {
        main: SetEffectSetting(-1, 7, 128, 128, 128),
            SetEffectSetting(0, 0, 240, 240, 240),
            SetEffectSetting(1, 0, 256, 256, 256),
            SetEffectSetting(2, 0, 2000, 200, 180);
    };
    assert_eq!(events.world.character_lights[&0].bright, [60; 3]);
    assert_eq!(events.world.character_lights[&0].shade, [45; 3]);
    assert_eq!(events.world.character_lights[&1].bright, [64; 3]);
    assert_eq!(events.world.character_lights[&2].shade, [119, 37, 33]);
    let mut light = events.world.character_lights[&0].clone();
    let mut target = events.world.character_lights[&1].clone();
    target.color_step = 2;
    light.approach(&target);
    assert_eq!(light.bright, [62; 3]);
    light.approach(&target);
    assert_eq!(light.bright, [64; 3]);
}
#[test]
fn general_shims_run_non_title_events_with_shared_state_and_ordered_waits() {
    let main = commands![SpawnEvent(42), evaluate(), YieldCommand(0, 2)];
    let child = commands![
        YieldCommand(0, 0),
        CreateSceneActor(77, 100, 200, 300, 0, 1234, 0, 0),
        SetActorProperty(77, 2, 450),
        // Preserve the previous Y returned by set_actor_property in shared data.
        save_result(0x100),
        ConfigureActorAnimation(77, -1, 12, 0, 1),
        YieldCommand(0, 1),
        PlayCameraTrack(555, 0, 0),
    ];
    let mut resources = bound_model(1234, 99, model([12], 30));
    resources.bindings.insert(555, (ResourceKind::Camera, 22));
    let mut events = runtime(program(&main, &child), resources, Default::default());
    checkpoints! { events;
        now: events.actor(77).position => [100., 450., 300.], events.scalar(0x100) => 200,
            events.world.camera.is_none(), events.active_instances() => 2;
        after(1): events.world.camera.as_ref().unwrap().resource => 22,
            events.world.camera.as_ref().unwrap().start_tick => 1, events.active_instances() => 1;
        after(1): events.active_instances() => 0;
    }
}

#[test]
fn replacing_a_visible_model_has_no_gap_and_still_initializes_its_transform() {
    for replacement in [99, 100] {
        let resources = ResourceLibrary {
            bindings: [
                (99, (ResourceKind::Model, 99)),
                (100, (ResourceKind::Model, 100)),
            ]
            .into(),
            models: [(99, model([12, 36], 30)), (100, model([12, 36], 30))].into(),
            ..Default::default()
        };
        let world = field_world();
        let mut events = scene! {
            from world, resources;
            main: CreateSceneActor(7, 0, 0, 0, 0, 99, 0, 0), YieldCommand(0, 1),
                DespawnActor(7),
                SpawnSceneryActor(7, 0, 0, 0, 0, replacement, 0, 0),
                SetActorProperty(7, 30, 200),
                SetActorProperty(7, 7, 1),
                SetActorProperty(7, 35, 45),
                SetActorProperty(7, 7, 0),
                SetActorProperty(7, 36, -30),
                SetActorAnimationProperty(7, 2, 6),
                MoveActor(7, 100, 0, 0, 2);
        };
        assert!(events.actor(7).visible_from > events.world.tick);
        let instance = events.actor(7).instance;
        events.after(1);
        let block = events.actor(7);
        assert_ne!(block.instance, instance);
        assert_eq!(block.visible_from <= events.world.tick, replacement == 99);
        assert_eq!(block.model_scale(), [2., 1., 1.]);
        assert_eq!(block.tilt_degrees(), [45., -30.]);

        let new_instance = block.instance;
        let presented = events.world.field_model_actor(7).unwrap();
        assert_eq!(presented.instance, instance);
        assert_eq!(presented.model_scale(), [1.; 3]);
        assert!(presented.field_model_pose().visible());
        events.after(1);
        let presented = events.world.field_model_actor(7).unwrap();
        assert_eq!(presented.instance, new_instance);
        assert_eq!(presented.model_scale(), [2., 1., 1.]);
        let walk = presented.field_model_animation().unwrap();
        assert_eq!((walk.slot, walk.blend_ticks), (36, 8));
        let start = events.world.field_model_start(7).unwrap();
        assert_eq!(start.instance, new_instance);
        assert_eq!(start.tick + 1, events.world.tick);
        let idle = start.animation.as_ref().unwrap();
        assert_eq!((idle.slot, idle.sample(start.tick, 0, 30.)), (12, 12.));
    }
}

#[test]
fn scripted_reveals_wait_one_actor_update_on_the_field_and_draw_immediately_in_battle() {
    for battle in [false, true] {
        let mut world = raw_actor_world(7, Actor::new(7, [0.; 3]));
        if battle {
            world.battle_event = Some(battle_event::State::new(45.).unwrap());
        } else {
            world.current_field =
                Some(resonance_content::field::document::Key::new("fields/scene-217").unwrap());
            world.field_camera = Some(Default::default());
        }
        let resources = model_resources(7, model([12], 30));
        let mut events = scene! {
            from world, resources;
            main: SetActorProperty(7, 12, 1), YieldCommand(0, 1),
                SetActorProperty(7, 12, 0), YieldCommand(0, 1),
                SetActorProperty(7, 12, 1),
                SetActorProperty(7, 12, 0);
        };
        assert!(events.actor(7).appearance.model_hidden);
        events.after(1);
        let actor = events.actor(7);
        assert!(!actor.appearance.model_hidden);
        assert_eq!(actor.visible_from <= events.tick(), battle);
        events.after(1);
        let actor = events.actor(7);
        assert!(!actor.appearance.model_hidden);
        assert!(actor.visible_from <= events.tick());
    }
}

#[test]
fn actor_attachments_start_hidden_and_script_toggles_are_instance_local() {
    let resources = bound_model(
        99,
        99,
        ModelResource {
            names: vec!["body".into(), "optional-accessory".into()],
            hidden_nodes: [1].into(),
            ..Default::default()
        },
    );
    let world = field_world();
    let mut events = scene! {
        from world, resources;
        main: SpawnActor(7, 0, 0, 0, 0, 99, 0, 0),
            SpawnActor(8, 0, 0, 0, 0, 99, 0, 0),
            CreateSceneActor(9, 0, 0, 0, 0, 99, 0, 0),
            SpawnInteractionActor(10, 0, 0, 0, 0, 99, 0, 0),
            SetActorProperty(7, 18, 1), YieldCommand(0, 1),
            SetActorProperty(7, 39, -1),
            SetActorNodeVisibility(7, 1, 1),
            AttachActorToMember(8, 7, 0), YieldCommand(0, 1),
            SetActorNodeVisibility(7, 0, 0),
            SetActorProperty(7, 39, -3),
            AttachActorToMember(8, 7, -1);
    };
    let presented = |world: &GameWorld| {
        let parent = world.field_model_actor(7).unwrap();
        let child = world.field_model_actor(8).unwrap();
        (
            parent.field_model_pose().draw_layer,
            parent.appearance.hidden_nodes.clone(),
            child.attachment.as_ref().map(|a| a.actor),
        )
    };
    for id in [7, 9, 10] {
        assert_eq!(events.actor(id).appearance.hidden_nodes, [1].into());
    }
    for expected in [
        (1, [1].into(), None),
        (-1, [].into(), Some(7)),
        (-3, [0].into(), None),
        (2, [0].into(), None),
    ] {
        events.after(1);
        assert_eq!(presented(&events.world), expected);
    }
    assert_eq!(events.actor(8).field_model_pose().draw_layer, 1);
    assert_eq!(events.actor(8).appearance.hidden_nodes, [1].into());
}

#[test]
fn unknown_native_stops_with_event_and_pc_context() {
    let error = EventRuntime::new(
        program(&[0x20f0, 0x20ff], &[0x20ff]),
        Arc::new(ResourceLibrary::default()),
    )
    .err()
    .unwrap();
    let text = format!("{error:#}");
    assert!(text.contains("handle 1"));
    assert!(text.contains("PC 0x0000"));
    assert!(text.contains("0xf0"));
}

#[test]
fn scene_actor_lighting_persists_until_the_script_restores_automatic_lighting() {
    let resources = bound_model(1234, 99, model([], 30));
    let mut events = scene! {
        from Default::default(), resources;
        main: CreateSceneActor(77, 0, 0, 0, 0, 1234, 0, 0),
            SetActorProperty(77, 42, 16),
            SetActorProperty(77, 43, 255),
            SetActorProperty(77, 44, 16), YieldCommand(0, 3),
            SetActorProperty(77, 14, 0), YieldCommand(0, 1);
    };
    for _ in 0..3 {
        assert_eq!(events.actor(77).tint, [16, 255, 16]);
        events.after(1);
    }
    assert_eq!(events.after(1).actor(77).tint, [64; 3]);
}

#[test]
fn script_lighting_persists_only_when_the_actor_requests_it() {
    // Both flags disable culling, but only custom lighting retains colour.
    for property in [13, 14] {
        let world = actor_world(77, 1);
        let mut events = scene! {
            from world, Default::default();
            main: SetActorProperty(77, property, 1),
                SetActorProperty(77, 42, 191), YieldCommand(0, 1),
                SetActorProperty(77, 44, 255), YieldCommand(0, 2),
                SetActorProperty(77, property, 0), YieldCommand(0, 1);
        };
        assert_eq!(events.actor(77).tint, [191, 64, 64]);
        events.after(1);
        let red = if property == 14 { 191 } else { 64 };
        assert_eq!(events.actor(77).tint, [red, 64, 255]);
        events.after(1);
        let held = if property == 14 {
            [191, 64, 255]
        } else {
            [64; 3]
        };
        assert_eq!(events.actor(77).tint, held);
        assert_eq!(events.after(2).actor(77).tint, [64; 3]);
    }
}

#[test]
fn custom_ambient_modulation_follows_opacity_on_actor_updates() {
    let world = actor_world(20, 164);
    assert!(world.actors[&20].ambient_modulation_enabled());
    let mut events = scene! {
        from world, Default::default();
        main: SetActorProperty(20, 14, 1), YieldCommand(0, 2),
            SetActorProperty(20, 8, 128), YieldCommand(0, 2),
            SetActorProperty(20, 8, 255), YieldCommand(0, 1);
    };
    // Scripts write after the actor update, so the enable bit changes next tick.
    checkpoints! { events;
        now: events.actor(20).ambient_modulation_enabled();
        after(1): !events.actor(20).ambient_modulation_enabled();
        after(1): events.actor(20).opacity => 128, !events.actor(20).ambient_modulation_enabled();
        after(1): events.actor(20).ambient_modulation_enabled();
        after(1): events.actor(20).opacity => 255, events.actor(20).ambient_modulation_enabled();
        after(1): !events.actor(20).ambient_modulation_enabled();
    }
}

#[test]
fn clearing_custom_lighting_retains_ambient_enable_state() {
    for (opacity, next_opacity) in [(128, 255), (255, 128)] {
        let world = actor_world(20, 164);
        let mut events = scene! {
            from world, Default::default();
            main: SetActorProperty(20, 14, 1),
                SetActorProperty(20, 8, opacity), YieldCommand(0, 2),
                SetActorProperty(20, 14, 0), YieldCommand(0, 2),
                SetActorProperty(20, 8, next_opacity), YieldCommand(0, 2);
        };
        events.after(1);
        let enabled = opacity != 255;
        assert_eq!(events.actor(20).ambient_modulation_enabled(), enabled);
        assert!(!events.after(1).actor(20).keeps_script_lighting());
        for _ in 0..3 {
            assert_eq!(
                events.after(1).actor(20).ambient_modulation_enabled(),
                enabled
            );
        }
        assert_eq!(i32::from(events.actor(20).opacity), next_opacity);
    }
}

#[test]
fn field_equipment_distinguishes_copied_shade_from_explicit_tint() {
    use symphonia_constants::{
        ActorProperty::{ShadeRed, TintGreen, TintRed},
        FieldEquipmentModelId,
    };
    let mut code = Vec::new();
    arg(&mut code, 77);
    arg(&mut code, TintRed.into());
    native(&mut code, Call::GetActorProperty, &[1, ShadeRed.into()]);
    code.extend([0x3000, 0x4000]);
    native(&mut code, Call::SetActorProperty, &[]);
    code.push(0x3000);
    // Same value as the default shade, but deliberately set by the script.
    native(
        &mut code,
        Call::SetActorProperty,
        &[77, TintGreen.into(), 48],
    );
    code.push(0x3000);
    native(&mut code, Call::GetActorProperty, &[77, TintRed.into()]);
    code.push(0x20ff);
    let scenario = Arc::unwrap_or_clone(program(&code, &[0x20ff]));
    let program = Arc::new(prepare_field_program(scenario));
    let axe = FieldEquipmentModelId::PreseaAxe.raw();
    for (model, steam, expected) in [
        (axe, true, [64, 24, 64]),
        (axe, false, [48, 48, 64]),
        (131308, true, [24, 24, 64]),
    ] {
        let mut world = actor_world(1, 1);
        let mut prop = Actor::new(model, [0.; 3]);
        prop.native_resource = Some(model);
        world.insert_actor(77, prop);
        let resources = ResourceLibrary {
            halve_actor_tint_writes: steam,
            ..Default::default()
        };
        let events = runtime(program.clone(), resources, world);
        assert_eq!(events.actor(77).tint, expected);
        assert_eq!(events.result(), if steam { 24 } else { 48 });
    }
}

#[test]
fn actor_color_channels_apply_the_imported_write_scale_only_on_assignment() {
    for (channel, halve_actor_tint_writes) in (42..=44).flat_map(|c| [(c, false), (c, true)]) {
        let world = actor_world(77, 131077);
        let (previous, current) = if halve_actor_tint_writes {
            (95, 128)
        } else {
            (191, 0)
        };
        let calls: &[(Call, &[i32], i32)] = &[
            (Call::GetActorProperty, &[77, channel], 64),
            (Call::SetActorProperty, &[77, channel, 191], 64),
            (Call::SetActorProperty, &[77, channel, 256], previous),
        ];
        let mut code = Vec::new();
        record_results(&mut code, calls);
        native(&mut code, Call::GetActorProperty, &[77, channel]);
        code.push(0x20ff);
        let resources = ResourceLibrary {
            halve_actor_tint_writes,
            ..Default::default()
        };
        let events = run_main(&code, resources, world);
        assert_results(calls, |address| events.scalar(address));
        assert_eq!(events.result(), current);
        assert_eq!(events.actor(77).tint[(channel - 42) as usize], 0);
    }
}

#[test]
fn a_script_can_enable_culling_for_an_initially_unculled_actor() {
    for property in [13, 14] {
        let mut actor = Actor::new(1, [0.; 3]);
        actor.cull_outside_view = false;
        let mut world = GameWorld::default();
        world.insert_actor(1, actor);
        scene! {
            from world, Default::default();
            main: SetActorProperty(1, property, 0);
            check e;
            now: e.actor(1).cull_outside_view, e.result() => 1;
        }
    }
}

#[test]
fn depth_property_returns_the_previous_bit_and_changes_presentation_state() {
    let code = commands![
        CreateSceneActor(77, 0, 0, 0, 0, 1234, 0, 0),
        SetActorProperty(77, 46, 3),
        // Low bit enables read-only depth.
        save_result(0x100),
        YieldCommand(0, 1),
        SetActorProperty(77, 46, 2),
        // Clear low bit restores writes.
        save_result(0x104),
    ];
    let resources = bound_model(1234, 99, ModelResource::default());
    let mut events = run_main(&code, resources, Default::default());
    checkpoints! { events;
        now: !events.actor(77).depth_write, events.scalar(0x100) => 0;
        after(1): events.actor(77).depth_write, events.scalar(0x104) => 1;
    }
}

#[test]
fn runtime_cannot_continue_after_a_failed_update() {
    let mut code = Vec::new();
    native(&mut code, Call::YieldCommand, &[0, 1]);
    code.extend([0x20f0, 0x20ff]);
    let mut events = run_main(&code, Default::default(), Default::default());
    let error = format!("{:#}", events.step().unwrap_err());
    for context in ["handle 1", "PC", "0xf0"] {
        assert!(error.contains(context), "{error}");
    }
    let tick = events.tick();
    assert!(events.step().unwrap_err().to_string().contains("stopped"));
    assert_eq!(events.tick(), tick);
}

#[test]
fn dialogue_completion_resumes_only_its_caller_and_cannot_fire_twice() {
    let main = commands![
        SpawnEvent(42),
        evaluate(),
        ConfigureDialogue(0, 4, -2, 200, 0, 0, 0, 1),
        YieldCommand(2, 0),
        ConfigureRendering(0, 7),
    ];
    let child = commands![YieldCommand(0, 1), ConfigureRendering(1, 9)];
    let program = program_with_dialogue(
        &main,
        &child,
        2,
        42,
        r#"empty = j"\0"; body = j"Wake up!\0";"#,
    );
    let mut events = runtime(program, Default::default(), Default::default());
    let dialogue = events.dialogue().operation.clone();
    dialogue.advance(8).unwrap(); // Text is ready; dismissal is still pending.
    assert_eq!(events.after(10).world.texture_bindings.get(&1), Some(&9));
    assert!(!events.world.texture_bindings.contains_key(&0));
    dialogue.complete(None).unwrap();
    checkpoints! { events;
        after(1): !events.world.texture_bindings.contains_key(&0);
        after(1): events.world.texture_bindings.get(&0) => Some(&7), events.active_instances() => 0,
            dialogue.complete(None).is_err();
    }
}

#[test]
fn choices_return_the_selected_line_and_completion_reason_once() {
    use resonance_events::dialogue::ChoiceExit;
    let single = r"Heading\nDescription\n";
    let paged = r"Heading\nDescription\f";
    let repeated = r"Heading\fDescription\nMore\f";
    for (reason, flags, expected_reason, heading, offset, last, selected_message_line) in [
        (ChoiceExit::Confirm, 0x104, 0, single, 0, 5, 3),
        (ChoiceExit::Cancel, 4, 1, single, 0, 5, 4),
        (ChoiceExit::Timeout, 0x104, -1, single, 0, 5, 5),
        (ChoiceExit::Confirm, 0x104, 0, paged, 2, 5, 3),
        (ChoiceExit::Confirm, 0x108, 0, single, 0, 8, 4),
        (ChoiceExit::Confirm, 0x108, 0, paged, 2, 8, 4),
        (ChoiceExit::Confirm, 0x104, 0, r"Short\n", 1, 5, 5),
        (ChoiceExit::Confirm, 0x104, 0, repeated, 2, 5, 5),
        (ChoiceExit::Cancel, 4, 1, repeated, 2, 5, 4),
    ] {
        let code = commands![
            ConfigureDialogue(1, 0, -2, 7, 0, 0, 0, 1),
            // Start at line 3 and include requests extending beyond the text.
            ShowChoice(1, 3, last, 30, flags),
            save_result(0x100),
            ConfigureRendering(0, 42),
        ];
        let lines = format!(r#"empty = j"\0"; choice = j"{heading}One\nTwo\nThree\0";"#);
        let program = program_with_dialogue(&code, &[0x20ff], 2, 42, &lines);
        let mut events = runtime(program, Default::default(), Default::default());
        let lines = events.world.choices[&1].selection.lines().unwrap();
        checkpoints! { events;
            now: lines.selected_line => ((flags & 0xff) as u8).min(5) - 1 - offset,
                (lines.first_line, lines.last_line) => (2 - offset, 4 - offset);
            after(4): events.world.texture_bindings.is_empty();
        }
        let choice = events.world.choices.get_mut(&1).unwrap();
        choice.selection.lines_mut().unwrap().selected_line = selected_message_line - 1 - offset;
        let callback = choice.clone();
        choice.finish(reason).unwrap();
        assert!(events.after(1).world.texture_bindings.is_empty());
        events.world.dialogue[&1].operation.complete(None).unwrap();
        checkpoints! { events;
            after(1): events.world.texture_bindings.is_empty();
            after(1): events.scalar(0x100) => i32::from(selected_message_line),
                events.scalar(0x24) => expected_reason, events.world.texture_bindings[&0] => 42,
                events.active_instances() => 0, callback.finish(reason).is_err();
        }
        events.cancel();
        assert!(events.world.choices.is_empty());
    }
}

#[test]
fn replacing_a_choice_window_invalidates_its_waiting_callback() {
    let main = commands![
        SpawnEvent(42),
        evaluate(),
        ConfigureDialogue(1, 0, -2, 7, 0, 0, 0, 0),
        ShowChoice(1, 1, 1, 0, 0x100),
    ];
    let child = commands![
        YieldCommand(0, 1),
        ConfigureDialogue(1, 0, -2, 7, 0, 0, 0, 0),
    ];
    let program = program_with_dialogue(&main, &child, 2, 42, r#"empty = j"\0";"#);
    let mut events = runtime(program, Default::default(), Default::default());
    let old = events.world.choices[&1].clone();
    events.after(1);
    assert!(
        old.finish(resonance_events::dialogue::ChoiceExit::Confirm)
            .is_err()
    );
    assert!(format!("{:#}", events.step().unwrap_err()).contains("cancelled"));
}

#[test]
fn external_media_wait_15_also_waits_for_dialogue_voice() {
    use std::sync::atomic::{AtomicBool, Ordering};
    for (stop_early, feedback) in [(false, false), (true, false), (false, true)] {
        let mut events = scene! {
            main: YieldCommand(0, 1), YieldCommand(14, 0),
                ConfigureRendering(0, 1), YieldCommand(15, 0),
                ConfigureRendering(1, 2);
        };
        let completion = feedback.then(|| Arc::new(AtomicBool::new(false)));
        events.world.voice = Some(resonance_events::VoicePlayback {
            resource: NativeValue::Scalar(655379),
            completion: completion.clone(),
            end_tick: Some(10),
        });
        events.after(if stop_early { 4 } else { 9 });
        assert_eq!(
            events.world.texture_bindings.len(),
            1,
            "decoded voice is ready, but its end wait must remain blocked"
        );
        if stop_early {
            events.world.voice = None;
        }
        if let Some(done) = completion {
            assert_eq!(events.after(3).world.texture_bindings.len(), 1);
            done.store(true, Ordering::Release);
        }
        assert_eq!(events.after(1).world.texture_bindings.len(), 1);
        assert_eq!(events.after(1).world.texture_bindings.len(), 2);
    }
}

#[test]
fn satisfied_service_waits_preserve_separate_resume_updates() {
    scene! {
        main: YieldCommand(15, 0),
            ConfigureRendering(0, 1), YieldCommand(15, 0),
            ConfigureRendering(1, 2);
        check e;
        now: e.world.texture_bindings.is_empty();
        after(1): e.world.texture_bindings.len() => 1;
        after(1): e.world.texture_bindings.len() => 2, e.active_instances() => 0;
    }
}

#[test]
fn voice_commands_ignore_unqualified_ids_and_honor_playback_waits() {
    let voice = 0xa0001;
    let mut world = GameWorld::default();
    world.voice_durations = Arc::new([(voice as u32, 4)].into());
    let mut events = scene! {
        from world, scene_resources();
        main: PlayVoice(24), PlayVoice(voice), YieldCommand(15, 0), PlayVoice(-1);
    };
    checkpoints! { events;
        now: events.world.movie.is_none(),
            events.world.voice.as_ref().unwrap().resource => NativeValue::Scalar(voice);
        after(2): events.active_instances() > 0;
        after(4): events.active_instances() => 0, events.world.voice.is_none();
    }
    assert!(matches!(events.audio(),
        [resonance_events::AudioCommand::Named(NamedAudioCommand::Voice { sound, .. }), resonance_events::AudioCommand::StopVoice] if sound.as_str()=="audio/sounds/scene-voice"));
}

#[test]
fn cancelling_a_scene_stops_its_scripts_and_invalidates_movie_callbacks() {
    let mut events = scene! {
        from Default::default(), scene_resources();
        main: PlayMovieBlocking(8), YieldCommand(15, 0), ConfigureRendering(0, 1);
    };
    let callback = events.world.movie.as_ref().unwrap().operation.clone();
    events.cancel();
    checkpoints! { events;
        now: callback.complete(None).is_err();
        after(1): events.active_instances() => 0, events.world.texture_bindings.is_empty();
    }
}

#[test]
fn changing_fields_moves_globals_but_retires_locals_actors_and_callbacks() {
    use symphonia_script::vm::Memory;
    let main = commands![
        ChangeField(340, -719, -371, 0, 0),
        ConfigureRendering(0, 99),
    ];
    let resources = scene_resources_for([340]);
    let other = resources.namespace().unwrap().native_key(332).unwrap();
    let destination = SceneDestination::Field {
        field: other,
        position: [0.; 3],
        heading: 0.,
    };
    assert_eq!(
        GameWorld::default().validate_destination(&destination, &resources),
        Err("field fields/scene-332 is not available".into())
    );
    let mut memory = Memory::default();
    for offset in [0x3c, 0x40, 0x3fc, 0x400, 0x800] {
        memory.write(offset, Width::S32, 123).unwrap();
    }
    let library = resources.namespace().unwrap();
    let global = library.native_asset("field", 340).unwrap();
    let local = symphonia_script::authored::AssetReference {
        family: "animation".into(),
        key: "animations/water/ripples".into(),
    };
    for (offset, asset) in [(0x3f8, &global), (0x810, &local)] {
        memory
            .write_value(offset, Width::S32, &NativeValue::Asset(asset.clone()))
            .unwrap();
    }
    let mut world = GameWorld::default();
    world.tick = 47;
    world.random_state = 0x12345678;
    world.event_flags.insert(27);
    world.actors.insert(1, Actor::new(1, [1., 2., 3.]));
    let mut events = from_memory(&main, resources, world, memory);
    let callback = events
        .world
        .field_transition
        .as_ref()
        .unwrap()
        .operation
        .clone();
    // A skit may use the current scenery's animation. The next field has its own rig.
    assert_eq!(
        events.persistent_assets().unwrap(),
        std::slice::from_ref(&global)
    );
    assert_eq!(events.skit_assets().unwrap(), [global, local]);
    let persistent = events.persistent_state().unwrap();
    assert!(callback.is_pending());
    assert_eq!(events.active_instances(), 1);
    assert!(events.flag(27));
    assert_eq!(events.scalar(0x800), 123);
    events.cancel();
    assert!(callback.complete(None).is_err());
    assert_eq!(events.active_instances(), 0);
    assert!(events.world.field_transition.is_none());
    let (world, memory) = persistent.into_world();
    assert_eq!(world.tick, 47);
    assert_eq!(world.random_state, 0x12345678);
    assert!(world.event_flags.contains(&27));
    assert!(world.actors.is_empty());
    for (offset, value) in [(0x40, 123), (0x3fc, 123), (0x400, 0), (0x800, 0)] {
        assert_eq!(
            memory.read(offset, Width::S32).unwrap(),
            value,
            "{offset:#x}"
        );
    }

    let mut child = from_memory(&[0x20ff], Default::default(), world, memory);
    child.set_global(16, -1).unwrap();
    child.set_global(255, i32::MAX).unwrap();
    events.copy_script_globals(&child).unwrap();
    let copied = [0x3c, 0x40, 0x3fc, 0x400, 0x800].map(|offset| events.scalar(offset));
    assert_eq!(copied, [123, -1, i32::MAX, 123, 123]);
}

#[test]
fn settled_camera_follows_the_previous_pose_until_a_command_retargets_it() {
    let mut actor = Actor::new(1, [0.; 3]);
    actor.motion = Some(ActorMotion {
        target: [100., 0., 0.],
        speed: 4.,
    });
    let mut world = controlled_world();
    world.controlled_actor = 1;
    world.actors.insert(1, actor);
    let mut rig = camera::CameraRig::default();
    rig.current_mut().follow = true;
    rig.current_mut().anchor_to_actor = true;
    rig.position_rate = 8.;
    rig.target_rate = 8.;
    rig.snap_follow_view(&world.actors);
    world.field_camera = Some(rig);
    let mut events = scene! {
        from world, ResourceLibrary::default();
        event: SetCameraTargetOffset(0, 0, 80);
    };
    for step in 0..2 {
        events.after(1);
        let rig = events.camera();
        assert_eq!(rig.target, [step as f32 * 4., 0., 0.]);
        assert_eq!(events.actor(1).position[0], (step + 1) as f32 * 4.);
        assert!(rig.settled());
    }
    events.actor_mut(1).motion = None;
    events.confirm(2);
    let rig = events.camera();
    assert_eq!(rig.target, [8., 0., 10.]);
    assert!(!rig.settled());
}

#[track_caller]
fn entry_camera(events: &EventRuntime) -> &camera::EntryCamera {
    let transfer = events.world.field_transition.as_ref().unwrap();
    transfer.camera.as_ref().unwrap()
}

#[test]
fn entry_camera_commands_leave_the_presented_camera_alone() {
    let mut code = Vec::new();
    native(&mut code, Call::SelectCamera, &[-1]);
    code.push(0x3000);
    native(&mut code, Call::SetCameraProperty, &[3, 6]);
    code.push(0x3000);
    native(&mut code, Call::SetCameraOrbit, &[334, 0, 6, 1890]);
    native(&mut code, Call::SetCameraTargetOffset, &[0, 0, 90]);
    for property in 8..=19 {
        native(&mut code, Call::SetCameraProperty, &[property, 123]);
        code.push(0x3000);
    }
    native(&mut code, Call::ResetCameraBounds, &[]);
    native(&mut code, Call::ChangeField, &[332, 1086, 1382, 1, 324]);
    code.push(0x20ff);
    let mut world = GameWorld::default();
    world.controlled_actor = 1;
    let mut rig = camera::CameraRig::default();
    rig.current_mut().position_bounds = [[-50., 50.]; 3];
    world.field_camera = Some(rig);
    let events = run_main(&code, scene_resources_for([332]), world);
    let current = events.camera();
    assert_eq!(current.current().angles, [0.; 3]);
    assert_eq!(current.current().offset, [0.; 3]);
    assert_eq!(current.current().position_bounds, [[-50., 50.]; 3]);
    assert_eq!(current.position_rate, 6.);
    let entry = entry_camera(&events);
    assert_eq!(entry.camera.actor, resonance_events::CONTROLLED_ACTOR);
    assert_eq!(entry.camera.angles, [334., 0., 6.]);
    assert_eq!(entry.camera.offset, [0., 0., 90.]);
    assert_eq!(entry.camera.position_bounds, [[-100000., 100000.]; 3]);
    assert_eq!(entry.camera.target_bounds, [[-100000., 100000.]; 3]);
    assert!(!current.settled());
    assert_eq!(entry.position_rate, 8.);
    assert_eq!(entry.target_rate, 8.);
}

#[test]
fn entry_camera_preserves_explicit_actor_targets() {
    for actor in [1, 20, resonance_events::CONTROLLED_ACTOR] {
        let mut world = controlled_world();
        world.controlled_actor = 1;
        world.actors.insert(1, Actor::new(1, [0.; 3]));
        world.actors.insert(20, Actor::new(20, [100., 200., 300.]));
        let events = scene! {
            from world, scene_resources_for([332]);
            main: SelectCamera(-1),
                SetCameraTargetActor(20),
                SetCameraTargetActor(actor),
                ChangeField(332, 0, 0, 0, 0);
        };
        let entry = entry_camera(&events);
        assert_eq!(entry.camera.actor, actor);
    }
}

#[test]
fn script_fades_advance_before_drawing_and_keep_fractional_interruption_state() {
    let start = |calls: &[(Call, &[i32])], alpha| {
        let mut world = GameWorld::default();
        world.tick = 100;
        world.fade = Some(Fade {
            start_tick: 0,
            duration: 1,
            from: alpha,
            to: alpha,
            white: false,
        });
        run_main(&script(calls), Default::default(), world)
    };
    let alpha = |events: &EventRuntime| events.fade().alpha(events.tick());
    for mode in [1, 3] {
        let mut events = start(&[(Call::SetTransitionMode, &[mode, 20])], 0.);
        // Hole VI311/312/320/330: state and video both show the first opacity
        // step on the command's own update.
        let mut previous = 0;
        for (elapsed, expected) in [(0, 13.8), (1, 26.6), (9, 129.), (19, 255.)] {
            events.after(elapsed - previous);
            let actual = alpha(&events);
            assert!(
                (actual - expected).abs() < 0.0001,
                "mode {mode}, tick {elapsed}"
            );
            assert_eq!(actual as u8, expected as u8);
            previous = elapsed;
        }
        assert_eq!(events.after(1).fade().white, mode == 3);
    }
    for (mode, from, expected) in [
        (0, 255., 229.5),
        (1, 0., 26.6),
        (2, 255., 229.5),
        (3, 0., 26.6),
    ] {
        let events = start(&[(Call::SetTransitionMode, &[mode, 0])], from);
        assert_eq!(events.fade().duration, 10);
        assert!((alpha(&events) - expected).abs() < 0.0001);
    }
    let mut events = start(
        &[
            (Call::SetTransitionMode, &[1, 20]),
            (Call::YieldCommand, &[0, 2]),
            (Call::SetTransitionMode, &[2, 3]),
        ],
        0.,
    );
    events.after(1);
    assert!((alpha(&events) - 26.6).abs() < 0.0001);
    events.after(1);
    let fade = events.fade();
    assert!((fade.from - 26.6).abs() < 0.0001);
    assert!((alpha(&events) - (26.6 - 26.6 / 3.)).abs() < 0.0001);
    assert!(fade.white);
    // Two commands before presentation see the initialized opacity one, not
    // the first command's not-yet-drawn 13.8, and preserve the fractional result.
    let events = start(
        &[
            (Call::SetTransitionMode, &[1, 20]),
            (Call::SetTransitionMode, &[0, 10]),
        ],
        0.,
    );
    assert!((alpha(&events) - 0.9).abs() < 0.0001);
    let dissolve = |events: &EventRuntime| {
        let scene = events.world.scene_dissolve.as_ref().unwrap();
        scene.alpha(events.tick())
    };
    let mut events = start(&[(Call::SetTransitionMode, &[4, 10])], 0.);
    assert_eq!(
        alpha(&events),
        0.,
        "image dissolve must not raise a black overlay"
    );
    checkpoints! { events;
        now: dissolve(&events) => 255.;
        after(5): (dissolve(&events) - 127.).abs() < 0.001;
        after(5): dissolve(&events) => 0.;
    }
    let events = start(&[(Call::SetTransitionMode, &[5, 255])], 0.);
    assert_eq!(events.world.next_transition_white, Some(true));
    assert_eq!(
        alpha(&events),
        0.,
        "next-scene clear is not an immediate fade"
    );
}

#[test]
fn clear_field_handoff_releases_input_without_a_delayed_second_handoff() {
    for opacity in [0., 0.5, 255.] {
        let mut world = GameWorld::default();
        world.input_enabled = false;
        world.fade = Some(Fade {
            start_tick: 0,
            duration: 10,
            from: opacity,
            to: opacity,
            white: false,
        });
        let mut events = scene! {
            from world, Default::default();
            main: ReturnFieldControl(0), SetEventBit(42);
        };
        assert!(!events.flag(42));
        assert!(events.control_handoff_pending());
        if opacity < 1. {
            assert!(events.player_has_control());
            assert_eq!(events.world.brightness(), 1.);
            assert_eq!(events.fade().duration, 0);
            // A new event taking control must not be overwritten when this
            // supervisor resumes after its already completed handoff.
            events.world.input_enabled = false;
            assert!(!events.after(1).world.input_enabled);
        } else {
            assert!(!events.player_has_control());
            for _ in 0..9 {
                assert!(!events.after(1).world.input_enabled);
            }
            assert!(events.after(1).player_has_control());
        }
        assert!(events.flag(42));
        assert!(!events.control_handoff_pending());
    }
}

#[test]
fn model_contact_cull_command_swaps_signed_mode_and_resets_with_a_field_world() {
    for (input, expected) in [(1, 1), (257, 1), (-1, -1)] {
        let world = controlled_world();
        assert_eq!(world.model_contact_distance_cull, 0);
        let mut events = scene! {
            from world, Default::default();
            main: FieldSystem(22, input);
            event: FieldSystem(22, 0);
        };
        assert_eq!(events.world.model_contact_distance_cull, expected);
        assert_eq!(events.result(), 0);
        events.world.event_flags.insert(200);
        let (next_field, _) = events.persistent_state().unwrap().into_world();
        checkpoints! { events;
            now: next_field.model_contact_distance_cull => 0, next_field.event_flags.contains(&200);
            confirm(1): events.world.model_contact_distance_cull => 0,
                events.result() => i32::from(expected);
        }
    }
    assert_eq!(GameWorld::default().model_contact_distance_cull, 0);
}

#[test]
fn frame_feedback_can_be_enabled_and_restored_by_scripts() {
    scene! {
        from controlled_world(), Default::default();
        main: FieldSystem(18, 2);
        event: FieldSystem(18, 0);
        check e;
        now: e.world.frame_feedback => 2, e.result() => 0;
        confirm(1): e.world.frame_feedback => 0, e.result() => 2;
    }
}

#[test]
fn door_exit_owns_control_and_finishes_its_pose_sound_and_hinge_before_handoff() {
    use resonance_content::field::{Door, FIELD_SERVICE_MOTION_RESOURCE_BASE};
    use resonance_events::animation::slot;
    let mut resources = ResourceLibrary {
        doors: vec![Door {
            bone: 0,
            position: [0.; 3],
            approach: [12., 0., 0.],
            heading: 90.,
            pull: false,
            angle: -30.,
        }],
        ..scene_resources_for([340])
    };
    resources.animations.insert(
        FIELD_SERVICE_MOTION_RESOURCE_BASE + 1,
        model([20], 56).clips,
    );
    let mut player = model([slot::IDLE, slot::EVENT_IDLE, slot::EVENT_WALK], 60);
    let mut door_animation = Animation::new(FIELD_SERVICE_MOTION_RESOURCE_BASE + 1, 20, 56, 0);
    door_animation.source = animation::AnimationSource::Resource;
    player.service_motions.insert(
        resonance_content::field::ServiceMotion::OpenDoor,
        door_animation,
    );
    resources.models.insert(1, player);
    let mut world = field_world();
    world.controlled_actor = 1;
    world.input_enabled = true;
    world.actors.insert(1, Actor::new(1, [0.; 3]));
    world.actors.insert(
        999_996,
        Actor::new(resonance_content::field::SCENERY_RESOURCE_BASE, [0.; 3]),
    );
    let mut events = scene! { from world, resources; main: ChangeField(340, -762, -642, 0, 180); };
    assert!(events.actor(1).animation.is_none());
    let mut contact = None;
    for update in 1..=100 {
        assert!(!events.player_has_control());
        events.after(1);
        let actor = events.actor(1);
        match update {
            1 => {
                assert_eq!(actor.position, [0.; 3]);
                assert!(actor.motion.is_none());
                let animation = actor.field_model_animation().unwrap();
                assert_eq!(
                    (animation.slot, animation.start_tick),
                    (slot::EVENT_IDLE, 1)
                );
            }
            2 => {
                assert_eq!(actor.position, [0.; 3]);
                assert_eq!(actor.motion.as_ref().unwrap().target, [12., 0., 0.]);
            }
            3 => assert_eq!(actor.position, [6., 0., 0.]),
            _ => {}
        }
        if !events.audio().is_empty() {
            assert!(contact.is_none(), "door cue repeated");
            let animation = events.animation(1);
            checkpoints! { events;
                now: animation.resource => FIELD_SERVICE_MOTION_RESOURCE_BASE + 1,
                    animation.elapsed(events.tick(), 0) >= 24.,
                    matches!(events.audio(), [AudioCommand::Sound { id: 30,.. }] );
            }
            contact = Some(events.tick());
            assert!((events.fade().alpha(events.tick()) - (1. + 256. / 33.)).abs() < 0.0001);
            events.world.audio_commands.clear();
        }
        if let Some(contact) = contact {
            let elapsed = events.tick() - contact;
            if (1..=3).contains(&elapsed) {
                let hinge = &events.actor(999_996).appearance.bone_adjustments[&255];
                // Consecutive observed poses after contact: held, then opening.
                assert_eq!(hinge.angles[2], [0., -0.9375, -1.875][elapsed as usize - 1]);
            }
        }
        if let Some(request) = &events.world.field_transition {
            assert_eq!(
                request.map,
                scene_resources()
                    .library
                    .as_ref()
                    .unwrap()
                    .native_key::<resonance_content::field::document::Definition>(340)
                    .unwrap()
            );
            assert_eq!(events.tick() - contact.unwrap(), 33);
            assert_eq!(events.fade().alpha(events.tick()), 255.);
            let hinge = &events.actor(999_996).appearance.bone_adjustments[&255];
            assert_eq!(hinge.angles, [0., 0., -30.]);
            assert!(matches!(hinge.bone, resonance_events::BoneTarget::Index(0)));
            let operation = request.operation.clone();
            events.cancel();
            assert_eq!(operation.progress().outcome, Some(Outcome::Cancelled));
            assert!(events.world.field_transition.is_none());
            return;
        }
    }
    panic!("door exit never handed off");
}

#[test]
fn actor_queries_read_live_values_and_absent_actors_return_zero() {
    let mut actor = Actor::new(1, [-12.75, 23.75, 0.]);
    actor.autonomy = Some(Autonomy::new(Behavior::WanderNearHome, 1., actor.position));
    actor.face(42.);
    actor.target_heading = 180.;
    actor.light = Some(effect::CharacterLight {
        shade: [27, 37, 41],
        ..Default::default()
    });
    let mut world = GameWorld::default();
    world.controlled_actor = 1;
    world.actors.insert(1, actor);
    let mut code = Vec::new();
    let calls: &[(Call, &[i32], i32)] = &[
        (Call::GetActorProperty, &[999999, 1], -12),
        (Call::GetActorProperty, &[1, 4], 42),
        (Call::GetActorProperty, &[77, 4], 0),
        (Call::GetActorProperty, &[1, 8], 255),
        (Call::SetActorProperty, &[1, 15, 150], 600),
        (Call::GetActorProperty, &[1, 15], 150),
        (Call::SetActorProperty, &[1, 15, 200], 150),
        (Call::GetActorProperty, &[999999, 57], 27),
        (Call::SetActorProperty, &[1, 58, 255], 37),
        (Call::GetActorProperty, &[1, 58], 37),
        (Call::GetActorProperty, &[1, 59], 41),
        (Call::GetActorProperty, &[77, 57], 0),
        (Call::SetActorProperty, &[1, 38, 0], 1),
        (Call::GetActorProperty, &[1, 38], 0),
        (Call::SetActorProperty, &[1, 40, 3], 0),
        (Call::GetActorProperty, &[1, 40], 1),
    ];
    record_results(&mut code, calls);
    code.push(0x20ff);
    let resources = model_resources(
        1,
        ModelResource {
            toon_lighting: true,
            ..Default::default()
        },
    );
    let events = run_main(&code, resources, world);
    assert_results(calls, |address| events.scalar(address));
    assert_eq!(events.actor(1).autonomy.unwrap().radius, 200.);
    assert!(events.actor(1).appearance.secondary_motion_disabled);
}

#[test]
fn movement_speed_property_changes_an_active_move_and_survives_arrival() {
    const MOVEMENT_SPEED: i32 = 5;
    let mut actor = Actor::new(2, [0.; 3]);
    actor.autonomy = Some(Autonomy::new(Behavior::Stationary, 0., actor.position));
    let mut world = GameWorld::default();
    world.insert_actor(2, actor);
    let mut events = scene! {
        from world, Default::default();
        main: MoveActor(2, 25, 0, 0, i32::MIN | 4),
            SetActorProperty(2, MOVEMENT_SPEED, 3), YieldCommand(4, 2),
            GetActorProperty(2, MOVEMENT_SPEED);
    };
    // The setter returns the truncated previous rate, including timed moves.
    checkpoints! { events;
        now: events.result() => 6;
        after(1): events.actor(2).position => [3., 0., 0.];
        after(12): events.actor(2).position => [25., 0., 0.], events.actor(2).motion.is_none(),
            events.result() => 3;
    }
}

#[test]
#[ignore = "requires locally cooked party and equipment definitions; no devices"]
fn actor_luck_commands_reroll_once_and_read_equipment_bonuses_without_a_field_actor() {
    let session = Arc::new(common::session(&asset_root()));
    let data = session.rules.as_ref().unwrap().clone();
    let library = session.namespace.as_ref().unwrap().clone();
    let mut party = party::Party::new(&session, Default::default()).unwrap();
    for (index, luck) in [(0, 14), (5, 25)] {
        party.members[index].luck = luck;
        party.members[index].equipment = Default::default();
    }
    party.members[5].equipment[4] = Some(library.native_key(420).unwrap()); // Rabbit's Foot adds 30 derived luck.
    let mut world = party_world(party);
    world.controlled_actor = 6;
    world.random_state = 0x12345678;
    let owner = world.party.as_ref().unwrap().members[5].character.clone();
    let costume = world.party.as_ref().unwrap().members[5].costume.clone();
    let model_key = library
        .catalogue::<resonance_content::costumes::Entry>()
        .unwrap()
        .get(&costume)
        .unwrap()
        .field
        .clone()
        .unwrap();
    let models = library
        .catalogue::<resonance_content::field::document::Model>()
        .unwrap();
    let handle = u32::try_from(models.resolve(&model_key).unwrap()).unwrap();
    let mut actor = Actor::new(handle, [0.; 3]);
    actor.character = Some(owner.clone());
    actor.party_member = true;
    world.insert_actor(6, actor);
    let gameplay = world.gameplay_random;
    let mut code = Vec::new();
    for (slot, (call, args)) in [
        (Call::GetActorProperty, &[6, 112][..]),
        (Call::SetActorProperty, &[1, 66, 0][..]),
        (Call::GetActorProperty, &[1, 112][..]),
        (Call::SetActorProperty, &[999999, 66, 12345][..]),
        (Call::GetActorProperty, &[999999, 112][..]),
        (Call::GetActorProperty, &[6, 66][..]),
    ]
    .into_iter()
    .enumerate()
    {
        arg(&mut code, slot as i32);
        native(&mut code, call, args);
        code.extend([0x3000, 0x4000, 0x2046]);
    }
    code.push(0x20ff);
    let events = run_main(
        &code,
        ResourceLibrary {
            library: Some(library),
            models: [(
                handle,
                ModelResource {
                    key: Some(model_key),
                    character: Some(owner),
                    ..Default::default()
                },
            )]
            .into(),
            session_data: Some(session),
            menu_data: Some(data),
            ..Default::default()
        },
        world,
    );
    assert_eq!(
        events.world.texture_bindings,
        [(0, 55), (1, 0), (2, 14), (3, 290), (4, 59), (5, 0)].into()
    );
    assert_eq!(events.world.random_state, 191992145);
    assert_eq!(events.world.gameplay_random, gameplay);
    assert_eq!(events.party().members[5].luck, 29);
}

#[test]
#[ignore = "requires locally cooked character names and party definitions; no devices"]
fn dialogue_names_use_cooked_companion_names_and_saved_renames_but_reject_unknown_ids() {
    use resonance_events::dialogue::TextToken;
    let files = common::files(&asset_root());
    let mut text = resonance_content::session::GameText::load(&files).unwrap();
    assert_eq!(text.characters.len(), 10);
    let library = files.library().unwrap().clone();
    assert_eq!(text.characters[&character_key(&library, 10)], "Noishe");
    let session = SessionData::load(&files).unwrap();
    let mut party = party::Party::new(&session, Default::default()).unwrap();
    party.members[0].name = Some("Traveler".into());
    text.characters.remove(&library.native_key(2).unwrap());
    let lines = r#"
        leader = message_control(1, 1) + j"\0";
        companion = message_control(1, 10) + j"\0";
        unknown = message_control(1, 11) + j"\0";
        missing = message_control(1, 2) + j"\0";"#;
    let resources = Arc::new(ResourceLibrary {
        library: Some(library),
        text: Arc::new(text),
        ..Default::default()
    });
    let run = |body| {
        let world = party_world(party.clone());
        let code = commands![ConfigureDialogue(0, 64, -1, 1, 0, 0, 0, body)];
        EventRuntime::with_state(
            program_with_dialogue(&code, &[0x20ff], 2, 42, lines),
            resources.clone(),
            world,
            Default::default(),
        )
    };
    let events = run(1).unwrap();
    let dialogue = events.dialogue();
    assert!(
        matches!(dialogue.speaker.tokens.as_slice(), [TextToken::Text { text }] if text == "Traveler")
    );
    assert!(
        matches!(dialogue.body.tokens.as_slice(), [TextToken::Text { text }] if text == "Noishe")
    );
    for (body, expected) in [
        (2, "unbound character resource Scalar(11)"),
        (3, "message character name is not cooked"),
    ] {
        let error = format!("{:#}", run(body).err().unwrap());
        assert!(error.contains(expected), "{error}");
    }
}

#[test]
fn sprite_overlay_handles_and_properties_preserve_independent_draw_state() {
    let mut code = Vec::new();
    let id = 77;
    let handle = 0xffff0000u32 as i32;
    native(&mut code, Call::ResolveScriptResource, &[38]);
    native(
        &mut code,
        Call::CreateOverlay,
        &[id, handle, 320, 240, -1, 72, 30, 255, 128, 0, 200, 0, 12],
    );
    native(&mut code, Call::ReleaseScriptResource, &[handle]);
    let calls: &[(Call, &[i32], i32)] = &[
        (Call::GetActorProperty, &[id, 62], 0),
        (Call::SetActorProperty, &[id, 62, 258], 0),
        (Call::GetActorProperty, &[id, 62], 2),
        (Call::SetActorProperty, &[id, 30, 150], 100),
        (Call::SetActorProperty, &[id, 31, -50], 100),
        (Call::SetActorProperty, &[id, 32, 200], 100),
        (Call::SetActorProperty, &[id, 37, -45], 30),
        (Call::SetActorProperty, &[id, 42, 300], 255),
        (Call::SetActorProperty, &[id, 43, -1], 128),
        (Call::SetActorProperty, &[id, 44, 64], 0),
        (Call::SetActorProperty, &[id, 8, 0], 0),
        (Call::SetActorProperty, &[id, 4, 180], -45),
    ];
    record_results(&mut code, calls);
    native(&mut code, Call::YieldCommand, &[0, 2]);
    native(&mut code, Call::DespawnActor, &[id]);
    code.push(0x20ff);
    let mut resources = ResourceLibrary::default();
    resources.bindings.insert(38, (ResourceKind::Overlay, 900));
    let steam = run_main(
        &code,
        ResourceLibrary {
            halve_actor_tint_writes: true,
            ..resources.clone()
        },
        Default::default(),
    );
    assert_eq!(steam.scalar(0x11c), 255);
    assert_eq!(steam.world.overlays[&id].rgba, [150, 0, 32, 0]);
    let mut events = run_main(&code, resources, Default::default());
    assert_results(calls, |address| events.scalar(address));
    let overlay = &events.world.overlays[&id];
    let OverlayKind::Sprite(sprite) = &overlay.kind else {
        panic!()
    };
    checkpoints! { events;
        now: (sprite.image, sprite.depth, sprite.scale) => (2, 12, [1.5, -0.5, 2.]),
            overlay.rgba => [44, 255, 64, 0], overlay.size => [-1, 72], overlay.resource => 900,
            events.actor(id).resource => None;
    }
    events.after(1);
    let actor = events.actor(id);
    checkpoints! { events;
        now: (actor.heading, actor.target_heading) => (-45., 180.), actor.visible,
            events.world.overlays[&id].alpha(events.world.tick) => 200;
        after(1): !events.world.overlays.contains_key(&id), !events.has_actor(id);
    }
}

#[test]
fn sprite_overlay_fades_advance_on_ticks_and_stop_without_removing_the_actor() {
    let id = 77;
    let mut resources = ResourceLibrary::default();
    resources.bindings.insert(38, (ResourceKind::Overlay, 900));
    let mut events = scene! {
        from Default::default(), resources;
        main: CreateOverlay(id, 38, 0, 0, -1, -1, 0, 255, 255, 255, 120, 4, 0), YieldCommand(0, 4),
            SetActorProperty(id, 15, -40), YieldCommand(0, 5),
            SetActorProperty(id, 8, 60),
            SetActorProperty(id, 15, 30);
    };
    for (tick, alpha) in [0, 0, 30, 60, 90, 120, 80, 40, 0, 0, 0, 30, 60]
        .into_iter()
        .enumerate()
    {
        if tick > 0 {
            events.after(1);
        }
        let overlay = &events.world.overlays[&id];
        // Rendering repeatedly, including at a future timestamp, never advances a fade.
        assert_eq!(overlay.alpha(events.world.tick), alpha);
        assert_eq!(overlay.alpha(events.world.tick + 1000), alpha);
        let OverlayKind::Sprite(sprite) = &overlay.kind else {
            panic!()
        };
        if matches!(tick, 8 | 12) {
            assert_eq!(sprite.alpha_step, 0.);
        }
    }
    assert!(events.actor(id).visible);
    assert_eq!(events.world.overlays[&id].rgba[3], 60);
}

#[test]
fn numbered_world_cinematics_keep_the_following_scene_and_retire_the_caller() {
    for args in [[516, 416, 3615, -659, 396, 0], [518, 3001, 271, 0, 0, 6]] {
        let resources = scene_resources();
        let library = resources.library.as_ref().unwrap().clone();
        let mut events = scene! {
            from GameWorld::default(), resources;
            main: PlayWorldCinematic(..args), SetEventBit(100);
        };
        let request = events.world.world_transition.as_ref().unwrap().clone();
        let following = if args[1] >= 3000 {
            SceneDestination::Landmark {
                key: library.native_key(args[2] as u32).unwrap(),
                direction: args[5] as i16,
            }
        } else {
            SceneDestination::Field {
                field: library.native_key(args[1] as u32).unwrap(),
                position: [args[2] as f32, args[3] as f32, args[4] as f32],
                heading: args[5] as f32,
            }
        };
        assert_eq!(
            request.target,
            WorldTarget::Cinematic {
                key: library.native_key(args[0] as u32).unwrap(),
                original: Some(args[0] as u16),
                following
            }
        );
        assert!(!events.after(120).flag(100));
        assert!(request.operation.is_pending());
        events.cancel();
        checkpoints! { events;
            now: request.operation.progress().outcome => Some(Outcome::Cancelled),
                !events.flag(100), request.operation.complete(None).is_err();
        }
    }
}

#[test]
fn original_193_camera_return_retains_dormant_parameters_without_changing_view() {
    let build = |write_zoom| {
        let mut code = Vec::new();
        // Original Steam193 ordinary-camera restoration, including its dormant
        // zoom command after SelectCamera(0), not an invented path activation.
        native(&mut code, Call::SelectCamera, &[0]);
        native(&mut code, Call::ResetCameraBounds, &[]);
        if write_zoom {
            native(
                &mut code,
                Call::CameraPathCommand,
                &[7, 2700, i32::MIN | 1, 0, 0, 0],
            );
        }
        for property in [3, 4] {
            native(&mut code, Call::SetCameraProperty, &[property, 1]);
        }
        native(&mut code, Call::SetCameraOrbit, &[333, 0, 42, 1746 - 400]);
        native(&mut code, Call::SetCameraTargetOffset, &[0, 0, 87]);
        for (property, value) in [
            (9, 909),
            (15, -130),
            (13, 1535),
            (19, 719),
            (8, -517),
            (14, -1317),
            (10, -2200),
            (16, -1049),
            (11, 795),
            (17, 1951),
        ] {
            native(&mut code, Call::SetCameraProperty, &[property, value]);
        }
        let record = |code: &mut Vec<u16>, operation, address| {
            native(code, Call::CameraPathCommand, &[operation, 0, 0, 0, 0, 0]);
            code.extend([0x1200, address]);
            native(code, Call::ReadResultRegister, &[0]);
            code.extend([0x3010, 0x3000]);
        };
        record(&mut code, 8, 0x100);
        native(&mut code, Call::CameraPathCommand, &[0, 1, 0, 0, 0, 0]);
        record(&mut code, 1, 0x10c);
        native(&mut code, Call::YieldCommand, &[0, 20]);
        record(&mut code, 8, 0x104);
        native(&mut code, Call::SelectCamera, &[-2]);
        record(&mut code, 8, 0x108);
        code.push(0x20ff);
        let mut world = controlled_world();
        world.controlled_actor = 1;
        world.insert_actor(1, Actor::new(1, [-1275., 425., 0.]));
        let mut rig = camera::CameraRig::following(1);
        rig.snap_follow_view(&world.actors);
        rig.start_path();
        rig.motion.as_mut().unwrap().fov = camera::motion::FovTween::new(21.);
        assert_eq!(rig.fov_degrees(), 21.); // Existing Some still means active.
        world.field_camera = Some(rig);
        run_main(&code, Default::default(), world)
    };
    let mut events = build(true);
    let mut control = build(false);
    assert_eq!(events.scalar(0x100), 2100);
    assert_eq!(events.scalar(0x10c), 1);
    for _ in 0..8 {
        let rig = events.camera();
        let baseline = control.camera();
        let fov = &rig.dormant_motion.as_ref().unwrap().fov;
        checkpoints! { events;
            now: rig.motion.is_none(), fov.value => 21., !fov.settled(),
                rig.selected => baseline.selected, rig.position => baseline.position,
                rig.target => baseline.target, rig.fov_degrees() => baseline.fov_degrees(),
                rig.fov_degrees() => 27.;
        }
        // Dormant state does not alter serialized ordinary-camera settings.
        assert_eq!(
            serde_json::to_value(rig.settings(1).unwrap()).unwrap(),
            serde_json::to_value(baseline.settings(1).unwrap()).unwrap()
        );
        for runtime in [&mut events, &mut control] {
            runtime.actor_mut(1).position[0] += 5.;
            runtime.after(1);
        }
    }
    assert_eq!(events.after(20).scalar(0x104), 2100);
    assert_eq!(events.scalar(0x108), 2700);
    let rig = events.camera();
    assert_eq!(rig.motion.as_ref().unwrap().fov.value, 27.);
    assert!(rig.motion.as_ref().unwrap().fov.settled());
    assert!(rig.dormant_motion.is_none());

    for args in [
        [7, 0, i32::MIN | 1, 0, 0, 0],
        [7, 2800, 0, 0, 0, 0],
        [3, 1, 0, 0, 0, 0],
        [20, 0, 0, 0, 0, 0],
    ] {
        let code = commands![CameraPathCommand(..args)];
        assert!(
            EventRuntime::with_state(
                program(&code, &[0x20ff]),
                Arc::new(ResourceLibrary::default()),
                GameWorld::default(),
                Default::default()
            )
            .is_err()
        );
    }
}

#[test]
fn camera_path_toggle_returns_the_old_mode_and_samples_the_last_target() {
    let mut world = GameWorld::default();
    world.insert_actor(106, Actor::new(1, [-10., 0., -10.]));
    let mut events = scene! {
        from world, Default::default();
        main: SelectCamera(-2),
            CameraPathCommand(0, 1, 0, 0, 0, 0),
            CameraPathCommand(9, 106, 0, 0, 0, 0),
            CameraPathCommand(2, 0, 0, 0, 0, 0),
            ReadResultRegister(0), YieldCommand(0, 1),
            CameraPathCommand(2, 0, 0, 0, 0, 0),
            ReadResultRegister(0);
    };
    assert_eq!(events.result(), 1);
    assert_eq!(events.after(1).result(), 0);
    let rig = events.camera();
    let path = rig.motion.as_ref().unwrap();
    assert_eq!(path.mode, 1);
    assert_eq!(path.target, [-10., 0., -10.]);
    assert_eq!(path.angles.value, [45., 0., 270.]);
}

fn camera_track_resources(keys: &[resonance_content::CameraKey]) -> ResourceLibrary {
    let motion = resonance_content::camera_motion::CameraMotion::from_keys(keys).unwrap();
    ResourceLibrary {
        bindings: [(555, (ResourceKind::Camera, 22))].into(),
        camera_tracks: [(22, motion)].into(),
        ..Default::default()
    }
}

#[test]
fn camera_paths_take_over_tracks_and_new_tracks_restore_playback() {
    let mut key = resonance_content::CameraKey::looking_at(0., [200., 300., 400.], [0.; 3]);
    key.orientation = [0., 0., 0., 1.];
    let resources = camera_track_resources(&[
        key.clone(),
        resonance_content::CameraKey {
            time: 4.,
            ..key.clone()
        },
    ]);
    let mut events = scene! {
        from controlled_world(), resources;
        main: PlayCameraTrack(555, 0, 0),
            SelectCamera(-2),
            CameraPathCommand(0, 1, 0, 0, 0, 0),
            CameraPathCommand(3, 9, 8, 7, i32::MIN | 1, 0),
            CameraPathCommand(14, 90, 0, 0, i32::MIN | 1, 0);
        event: PlayCameraTrack(555, 0, 0);
    };
    events.after(3);
    let camera = events.camera();
    assert_eq!(camera.position, [9., 8., 7.]);
    assert_eq!(camera.target, [9., 1008., 7.]);
    assert_eq!(camera.up, [0., 0., 1.]);
    assert_eq!(camera.orientation, None);
    events.confirm(2);
    let camera = events.camera();
    assert!(camera.motion.is_none());
    assert!(camera.dormant_motion.is_some());
    assert_eq!(camera.position, [200., 300., 400.]);
    assert_eq!(camera.target, [0.; 3]);
    assert!(
        camera
            .up
            .into_iter()
            .zip(key.up())
            .all(|(a, b)| (a - b).abs() < 0.000001)
    );
    let actual = camera.orientation.unwrap();
    assert!(
        actual
            .into_iter()
            .zip(key.orientation)
            .map(|(a, b)| a * b)
            .sum::<f32>()
            .abs()
            > 0.999999
    );
    // Wait for the one-shot track, independent of the follow camera.
    let task =
        field_task("script field; use game::camera; pub task main() { await camera::wait(); }");
    let handle = events.start_authored(task, "test::main", &[]).unwrap();
    assert!(events.after(3).is_active(handle));
    assert!(!events.after(8).is_active(handle));
}

#[test]
fn camera_tracks_hold_mapped_positions_then_resume_and_loop() {
    let resources = camera_track_resources(&[
        resonance_content::CameraKey::looking_at(0., [0.; 3], [0., 10., 0.]),
        resonance_content::CameraKey::looking_at(20., [40., 0., 0.], [0., 10., 0.]),
    ]);
    let mut world = controlled_world();
    world.field_camera = Some(Default::default());
    let mut events = scene! {
        from world, resources;
        main: PlayCameraTrack(555, 1, 1), MapCameraTrackPosition(0, 0, -100, 300, 0, 0, 0, 0);
        event: ConfigureCameraTrack(4, 100),
            ConfigureCameraTrack(0, 0), YieldCommand(0, 60),
            ConfigureCameraTrack(10, 0);
    };
    assert_eq!(events.after(10).camera().position, [10., 0., 0.]);
    events.confirm(31);
    // The native visit publishes frame 19.5 before advancing to query frame 20.
    assert_eq!(events.camera().position, [39., 0., 0.]);
    let camera = events.world.camera.as_ref().unwrap();
    checkpoints! { events;
        now: camera.frame() => 20., !camera.finished();
        after(30): events.camera().position => [29., 0., 0.],
            events.world.camera.as_ref().unwrap().frame() => 15., events.result() => 1;
    }

    // A mod can take over a looping scenario track without knowing its resource.
    let task = field_task(
        "script field; use game::camera; pub task main() {
            camera::set_orbit(0, 0, 500);
            await camera::wait();
        }",
    );
    let handle = events.start_authored(task, "test::main", &[]).unwrap();
    assert!(!events.after(6).is_active(handle));
    assert_eq!(events.camera().position, [0., -500., 0.]);
}

#[test]
fn actor_queries_follow_the_controlled_actor_through_a_scripted_move() {
    for (call, arguments) in [
        (Call::MoveActor, [999999, 30, 0, 0, 3]),
        (Call::MoveActorRelative, [999999, 90, 30, 3, 0]),
    ] {
        let mut world = controlled_world();
        world.controlled_actor = 2;
        let mut actor = Actor::new(2, [0.; 3]);
        actor.face(270.);
        world.insert_actor(2, actor);
        let setup = commands![GetActorHeading(999999)];
        let movement = script(&[
            (call, &arguments),
            (Call::IsActorMoving, &[999999]),
            (Call::YieldCommand, &[4, 999999]),
            (Call::IsActorMoving, &[999999]),
        ]);
        let mut events = runtime(program(&setup, &movement), Default::default(), world);
        assert_eq!(events.result(), 270);
        assert_eq!(events.confirm(1).result(), 1);
        assert_eq!(events.after(30).result(), 0);
        assert!(
            events
                .actor(2)
                .position
                .into_iter()
                .zip([30., 0., 0.])
                .all(|(actual, expected)| (actual - expected).abs() < 0.001)
        );
    }
}

#[test]
fn scenery_motion_layers_pause_and_clear_independently() {
    let mut world = field_world();
    world.actors.insert(999996, Actor::new(1, [0.; 3]));
    let resources = ResourceLibrary {
        models: [(1, ModelResource::default())].into(),
        animations: [(123, model([12], 20).clips)].into(),
        ..Default::default()
    };
    let mut events = scene! {
        from world, resources;
        main: ResolveScriptResource(123),
            ConfigureSceneryAnimation(999996, -1, -65536, 3, 100, 2),
            ConfigureSceneryAnimation(999996, 0, -65536, 0, 100, 8),
            SeekSceneryAnimation(1, -1, 5),
            SetSceneryAnimationRate(1, -1, 250),
            SetSceneryAnimationRate(1, 0, 200);
        event: ClearSceneryAnimation(999996, -1), YieldCommand(0, 1), ClearSceneryAnimation(1, 0);
    };
    events.after(30);
    let actor = events.actor(999996);
    let paused = actor.animation.as_ref().unwrap();
    checkpoints! { events;
        now: paused.sample(events.tick(), 0, 20.) => 10., paused.script_rate() => 2.5,
            actor.scenery_animations[&0].sample(events.tick(), 0, 20.) => 20.;
    }
    events.world.input_enabled = true;
    events.confirm(1);
    let actor = events.actor(999996);
    checkpoints! { events;
        now: actor.animation.is_none(),
            actor.scenery_animations[&0].sample(events.tick(), 0, 20.) => 20.;
        after(1): events.actor(999996).scenery_animations.is_empty();
    }
    let actor = events.world.field_model_actor(999996).unwrap();
    assert!(actor.scenery_animations.contains_key(&0));
    events.after(1);
    let actor = events.world.field_model_actor(999996).unwrap();
    assert!(actor.scenery_animations.is_empty());
}

#[test]
fn enemy_contact_uses_its_event_key_and_publishes_the_symbol_identity_once() {
    let main = script(&[SPAWN_ENEMY]);
    let child = commands![SetEventBit(123), YieldCommand(0, 2)];
    let world = controlled_world();
    let resources = enemy_resources();
    let mut events = runtime(program_kind(&main, &child, 0), resources, world);
    assert!(events.contact_enemy(90).unwrap());
    assert!(!events.contact_enemy(90).unwrap());
    // Contact already owns the foreground event; it must not fabricate a ring stun.
    let enemy = events.enemy(90);
    checkpoints! { events;
        now: enemy.pause_ticks => 0, enemy.stun_effect().is_none(), events.scalar(0x24) => 90;
        after(1): events.flag(123), !events.player_has_control();
    }
}

#[test]
#[ignore = "requires cooked party and EX skill definitions; no devices"]
fn sheena_personal_delays_contact_without_stunning_or_dispatching_the_enemy() {
    use resonance_content::{
        effect::sprite::CAMERA_DISC_SPRITE, menu_data::ex_effect::ENCOUNTER_EVASION,
    };

    let data = common::session(&asset_root());
    let mut world = controlled_world();
    world.controlled_actor = 1;
    world.insert_actor(1, Actor::new(1, [12., -4., 5.]));
    world.effect_palette.0[0] = [32, 48, 80, 255];
    let mut party = party::Party::new(&data, Default::default()).unwrap();
    let library = data.namespace.as_ref().unwrap().clone();
    let first = character_key(&library, 1);
    let owner = character_key(&library, 5);
    party.formation = vec![first.clone(), owner.clone()];
    let rules = &data.rules.as_ref().unwrap().ex_skills;
    let skill = rules.characters[&owner]
        .levels
        .iter()
        .flatten()
        .find(|key| rules.skills[*key].effects.contains(&ENCOUNTER_EVASION))
        .unwrap()
        .clone();
    let index = party.member_index(&owner).unwrap();
    let sheena = &mut party.members[index];
    sheena.ex_skills = [Some(skill), None, None, None];
    sheena.ex_gems[0] = 5;
    sheena.luck = 151;
    world.party = Some(party);
    let mut resources = enemy_resources();
    resources.library = Some(library);
    resources.session_data = Some(Arc::new(data));
    let main = script(&[SPAWN_ENEMY, (Call::PlayMovieBlocking, &[8])]);
    let child = commands![SetEventBit(123), YieldCommand(0, 2)];
    let mut events = runtime(program_kind(&main, &child, 0), resources, world);
    let contact_position = events.actor(90).position;
    let rng = events.world.random_state;
    assert!(events.world.blocked_by_movie());
    assert!(!events.contact_enemy(90).unwrap());
    assert_eq!(events.world.random_state, rng);
    let movie = events.world.movie.as_ref().unwrap();
    movie.operation.complete(None).unwrap();
    assert!(!events.contact_enemy(90).unwrap());
    assert!(events.player_has_control());
    events.world.party.as_mut().unwrap().formation = vec![first];
    assert!(!events.flag(123));
    let enemy = events.enemy(90);
    checkpoints! { events;
        now: enemy.pause_ticks => 0, enemy.stun_effect().is_none();
        after(1): events.world.billboards.len() => 1;
    }
    let (&id, disc) = events.world.billboards.first_key_value().unwrap();
    assert_eq!(disc.recipe, CAMERA_DISC_SPRITE);
    assert_eq!(disc.position, [12., -4., 105.]);
    assert_eq!(disc.rgba[..3], [32, 48, 80]);
    assert_eq!((disc.size, disc.alpha(events.tick())), ([372.; 2], 64.));
    events.after(7);
    let disc = events.particle(id);
    assert_eq!((disc.size, disc.alpha(events.tick())), ([148.; 2], 95.));
    assert!(!events.after(1).has_particles());

    // Contact stays suppressed through tick 29 even after Sheena leaves the formation.
    for _ in 0..20 {
        assert!(!events.contact_enemy(90).unwrap());
        events.after(1);
    }
    let actor = events.actor(90);
    assert_eq!(actor.position, contact_position);
    let walk = actor.animation.as_ref().unwrap();
    assert_eq!(walk.slot, animation::slot::WALK);
    assert!(walk.elapsed(events.tick(), 0) > 0.);
    assert!(!events.contact_enemy(90).unwrap());

    // On the last tick of grace the enemy can turn toward its scripted destination.
    let [x, y, z] = contact_position;
    let destination = [x + 2., y, z];
    let actor = events.actor_mut(90);
    actor.face(0.);
    actor.motion = Some(ActorMotion {
        target: destination,
        speed: 2.,
    });
    events.after(1);
    let actor = events.actor(90);
    checkpoints! { events;
        now: actor.position => contact_position, actor.heading > 0. && actor.heading <= 90.,
            !events.flag(123), events.contact_enemy(90).unwrap();
        after(1): events.actor(90).position => destination, events.flag(123);
    }
}

#[test]
fn animation_frame_wait_resumes_at_the_authored_frame_before_clip_end() {
    let mut actor = Actor::new(1, [0.; 3]);
    actor.scripted_animation = true;
    actor.animation = Some(Animation::new(1, 12, 30, 0));
    scene! {
        from raw_actor_world(1, actor), model_resources(1, model([12], 30));
        main: WaitActorAnimationFrame(1, 3), SetEventBit(123);
        check e;
        after(5): !e.flag(123);
        after(3): e.flag(123), e.tick() < 30;
    }
}

#[test]
fn screen_copy_passes_are_independent_and_return_their_previous_depth() {
    scene! {
        main: ConfigureScreenCopy(0, 12345),
            ConfigureScreenCopy(1, 17890), YieldCommand(0, 2),
            ConfigureScreenCopy(4, 0), YieldCommand(0, 2),
            ConfigureScreenCopy(1, 0);
        check e;
        now: e.world.screen_copy_depth => [123.45, 178.9];
        after(2): e.world.screen_copy_depth => [174., 178.9], e.result() => 12345;
        after(2): e.world.screen_copy_depth => [174., 0.];
    }
}

#[test]
fn ring_station_runs_its_interaction_and_keeps_glows_bounded() {
    let main = commands![CreateRingStation(42, 0, 0, 0, 13, 1)];
    let child = commands![YieldCommand(0, 120), SetEventBit(123)];
    let mut world = controlled_world();
    world.controlled_actor = 1;
    world.insert_actor(1, Actor::new(1, [0., -60., 0.]));
    let sources = std::collections::BTreeMap::from([(
        "field::station".into(),
        include_str!("../../../scripts/field/station.sym").into(),
    )]);
    let station = symphonia_script_compiler::compile(
        "field::station",
        &sources,
        &authored::native_declarations(),
    )
    .unwrap()
    .program;
    let station = Arc::new(station);
    let resources = ResourceLibrary {
        station_script: Some(station.clone()),
        bindings: [(1, (ResourceKind::Model, 1))].into(),
        models: [(1, model([12], 20))].into(),
        ..Default::default()
    };
    let mut events = runtime(program_kind(&main, &child, 0), resources, world);
    checkpoints! { events;
        now: events.has_interaction(42), events.interact(42).unwrap();
        after(4): !events.flag(123), events.particles().any(|p| p.recipe == 7);
        after(30): !events.flag(123), !events.player_has_control(),
            events.particles().any(|p| p.recipe == 7);
        after(70): !events.flag(123), !events.player_has_control(),
            !events.particles().any(|p| p.recipe == 7);
        after(150): events.flag(123), events.player_has_control(), events.actor(42).ring_station,
            (4..=24).contains(&events.world.billboards.len());
    }

    // A transfer must stop when its player is replaced, even if the actor ID is reused.
    assert!(events.interact(42).unwrap());
    events.after(4);
    events.world.insert_actor(1, Actor::new(1, [0., -60., 0.]));
    assert!(events.after(120).player_has_control());

    let actor = events.world.authored_actor(42).unwrap();
    let task = events
        .start_authored(
            station,
            "field::station::interact",
            &[NativeValue::Scalar(actor)],
        )
        .unwrap();
    assert!(
        events
            .after(16)
            .particles()
            .any(|p| p.operation.as_ref().is_some_and(Operation::is_pending))
    );
    events.cancel_authored(task).unwrap();
    assert!(!events.particles().any(|p| {
        p.operation
            .as_ref()
            .is_some_and(|op| op.progress().outcome == Some(Outcome::Cancelled))
    }));
    assert!(events.player_has_control());
}

#[test]
fn field_interaction_wraps_only_the_first_present_actor() {
    let binding = resonance_content::field::document::Interaction {
        actors: vec![102, 103],
        task: "test::main".into(),
    };
    let resources = ResourceLibrary {
        interactions: vec![(binding, interaction_task())],
        ..Default::default()
    };
    // Both interaction records point at the same GetEventActor callback.
    let callback = commands![GetEventActor()];
    let words = bytecode::scenario(&[0x20ff], &[(0, 102, &[]), (0, 103, &callback)]);
    let mut events = runtime(
        bytecode::decode(words).unwrap(),
        resources,
        controlled_world(),
    );
    events.world.insert_actor(103, Actor::new(1, [0.; 3]));
    for (first_visible, target, wrapped) in [
        (None, 103, true),
        (Some(true), 102, true),
        (Some(false), 103, false),
    ] {
        if let Some(visible) = first_visible {
            let mut first = Actor::new(1, [0.; 3]);
            first.visible = visible;
            events.world.insert_actor(102, first);
        }
        events.world.event_flags.remove(&43);
        checkpoints! { events;
            now: events.interact(target).unwrap();
            after(6): events.result() => target, events.flag(43) => wrapped,
                events.player_has_control();
        }
    }
}

fn start_authored_interaction(events: &mut EventRuntime, entry: &str) -> i32 {
    events.world.insert_actor(102, Actor::new(1, [0.; 3]));
    let actor = events.world.authored_actor(102).unwrap();
    events
        .start_authored(interaction_task(), entry, &[NativeValue::Scalar(actor)])
        .unwrap()
}

#[test]
fn authored_interaction_waits_for_the_scenario_callback_without_releasing_control() {
    let child = commands![
        GetEventActor(),
        EnableMappedInput(),
        YieldCommand(0, 2),
        GetEventActor(),
    ];
    let world = controlled_world();
    let mut events = runtime(
        program_record(&[0x20ff], &child, 0, 102),
        Default::default(),
        world,
    );
    start_authored_interaction(&mut events, "test::main");
    checkpoints! { events;
        after(1): events.result() => 102, !events.world.input_enabled;
        after(2): !events.flag(43);
        after(1): events.flag(43), !events.flag(44), !events.player_has_control();
        after(2): events.flag(44), events.player_has_control(), events.active_instances() => 0;
    }
}

#[test]
fn released_task_callbacks_wait_for_control_and_hold_it_until_completion() {
    let authored = field_task(
        r#"
        script field;
        use game::field;
        use game::actors;
        task recover() {
            await field::wait_ticks(2ticks);
            field::release_control();
        }
        pub task main(actor: actors::Actor, delay: ticks) {
            let recovery = spawn recover();
            await field::wait_ticks(delay);
            await actors::interact(actor);
            await recovery;
            await field::wait_ticks(20ticks);
        }
        pub task other() { await field::wait_ticks(8ticks); }
    "#,
    );
    let callback = commands![
        SetEventBit(90),
        EnableMappedInput(),
        YieldCommand(0, 6),
        SetEventBit(91),
    ];
    for (delay, replace) in [(1, false), (5, false), (5, true), (12, false)] {
        let world = controlled_world();
        let mut events = runtime(
            // Main retires into a slot before the authored parent. Late callbacks
            // must reserve control even when their VM won't run until next update.
            program_record(&commands![YieldCommand(0, 5)], &callback, 0, 102),
            Default::default(),
            world,
        );
        events.world.insert_actor(102, Actor::new(1, [0.; 3]));
        let actor = events.world.authored_actor(102).unwrap();
        let root = events
            .start_authored(
                authored.clone(),
                "test::main",
                &[NativeValue::Scalar(actor), NativeValue::Scalar(delay)],
            )
            .unwrap();
        events.after(3);
        if delay == 1 {
            assert!(events.flag(90));
            assert!(!events.player_has_control()); // Recovery cannot unlock the callback.
        } else {
            assert!(events.player_has_control());
            let other = events
                .start_authored(authored.clone(), "test::other", &[])
                .unwrap();
            assert!(events.after(7).is_active(other));
            assert!(!events.flag(90)); // Callback waits for the other owner.
        }
        if replace {
            // The queued callback must never run on a new occupant of the slot.
            events.world.insert_actor(102, Actor::new(2, [0.; 3]));
            assert!(!events.after(12).flag(90));
            assert!(!events.is_active(root));
            assert!(events.player_has_control());
            continue;
        }
        for _ in 0..30 {
            if events.flag(91) {
                break;
            }
            events.after(1);
            if events.tick() > delay as u32 {
                assert!(
                    !events.player_has_control() || events.flag(91),
                    "delay {delay}, tick {}",
                    events.tick()
                );
            }
        }
        assert!(events.flag(91));
        assert!(events.player_has_control());
        assert!(events.is_active(root));
        let other = events
            .start_authored(authored.clone(), "test::other", &[])
            .unwrap();
        events.cancel_authored(root).unwrap();
        assert!(events.is_active(other));
        assert!(!events.player_has_control()); // Cancelling the tail cannot unlock a new owner.
    }
}

#[test]
fn cancelled_and_unjoined_interactions_release_dialogue_and_input() {
    let child = commands![
        DisableMappedInput(),
        ConfigureDialogue(0, 4, -2, 4, 0, 0, 0, 1),
        YieldCommand(2, 0),
        SetEventBit(99),
    ];
    let program = program_with_dialogue(
        &[0x20ff],
        &child,
        0,
        102,
        r#"empty = j"\0"; body = j"The seal opens.\0";"#,
    );
    for entry in ["test::main", "test::detached"] {
        let mut events = runtime(program.clone(), Default::default(), controlled_world());
        let handle = start_authored_interaction(&mut events, entry);
        events.after(1);
        let dialogue = events.dialogue().operation.clone();
        assert!(events.world.mapped_input_disabled);
        if entry == "test::main" {
            events.cancel_authored(handle).unwrap();
        } else {
            events.after(1); // Parent returns without joining the callback's owner.
        }
        checkpoints! { events;
            now: !events.world.mapped_input_disabled,
                dialogue.progress().outcome => Some(Outcome::Cancelled),
                events.world.dialogue.is_empty(), events.active_instances() => 0;
            after(1): events.world.event_flags.is_empty(), events.player_has_control();
        }
    }
}

fn interaction_with_screen(child: &[u16]) -> (EventRuntime, i32) {
    let resources = modeled_party_resources();
    let mut world = controlled_world();
    let session = resources.session_data.as_ref().unwrap();
    world.party = Some(party::Party::new(session, Default::default()).unwrap());
    let mut events = runtime(program_record(&[0x20ff], child, 0, 102), resources, world);
    let handle = start_authored_interaction(&mut events, "test::main");
    events.after(1);
    (events, handle)
}

#[test]
fn cancelling_a_scenario_menu_retires_the_authored_interaction() {
    use symphonia_constants::MenuCommand;
    let child = commands![OpenMenu(MenuCommand::Main as i32)];
    let (mut events, _) = interaction_with_screen(&child);
    let menu = events.world.menu_request.take().unwrap();
    events.cancel_screen(&menu.operation);
    checkpoints! { events;
        now: menu.operation.progress().outcome => Some(Outcome::Cancelled),
            events.active_instances() => 0, events.player_has_control();
        after(1): !events.flag(43);
    }
}

#[test]
fn cancelling_the_interaction_withdraws_its_game_over_request() {
    use symphonia_constants::SessionCommand;
    let child = commands![ConfigureSession(SessionCommand::GameOver as i32, 0)];
    let (mut events, handle) = interaction_with_screen(&child);
    let operation = events
        .world
        .screen_request
        .as_ref()
        .unwrap()
        .operation
        .clone();
    events.cancel_authored(handle).unwrap();
    assert_eq!(operation.progress().outcome, Some(Outcome::Cancelled));
    assert!(events.world.screen_request.is_none());
    assert!(events.player_has_control());
}

#[test]
fn interaction_errors_retire_the_authored_parent() {
    let world = controlled_world();
    let mut events = runtime(
        program_record(&[0x20ff], &[0x2076, 0x20ff], 0, 102),
        Default::default(),
        world,
    );
    start_authored_interaction(&mut events, "test::main");
    let error = format!("{:#}", events.step().unwrap_err());
    assert!(error.contains("unsupported native 0x76"), "{error}");
    assert_eq!(events.active_instances(), 0);
    assert!(!events.flag(43));
}

fn interaction_task() -> Arc<Program> {
    field_task(
        r#"
        script field;
        use game::actors;
        use game::story;
        use game::field;
        pub task detached(actor: actors::Actor) {
            let child = spawn main(actor);
            await field::next_update();
        }
        pub task main(actor: actors::Actor) {
            await actors::interact(actor);
            story::set_flag(43, true);
            await field::wait_ticks(2ticks);
            story::set_flag(44, true);
        }
    "#,
    )
}

#[test]
fn ordinary_interactions_supply_their_actor() {
    let world = controlled_world();
    let mut events = runtime(
        program_kind(&[0x20ff], &commands![GetEventActor()], 0),
        Default::default(),
        world,
    );
    assert!(events.player_has_control());
    assert!(!events.interact(42).unwrap());
    events.world.insert_actor(42, Actor::new(1, [0.; 3]));
    assert!(events.interact(42).unwrap());
    assert_eq!(events.after(1).result(), 42);
}
