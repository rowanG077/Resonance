mod common;
#[path = "common/formation.rs"]
mod formation;
use formation::native_formation;
#[path = "../../game/tests/common/menu_fixture.rs"]
mod menu_source;
use resonance_events::*;
use std::sync::Arc;
use symphonia_script::{NativeCall as Call, Program, Width};
use symphonia_script_vm::NativeValue;

fn arg(code: &mut Vec<u16>, n: i32) {
    code.extend([0x0200, n as u16, (n as u32 >> 16) as u16, 0x3000, 0x4000]);
}
fn native(code: &mut Vec<u16>, op: Call, a: &[i32]) {
    for &a in a {
        arg(code, a);
    }
    code.push(0x2000 | u16::from(op as u8));
}
/// Encode a sequence of native calls followed by an event return.
fn script(calls: &[(Call, &[i32])]) -> Vec<u16> {
    let mut code = Vec::new();
    for &(call, args) in calls {
        native(&mut code, call, args);
    }
    code.push(0x20ff);
    code
}

fn steps(events: &mut EventRuntime, count: u32) {
    for _ in 0..count {
        events.step().unwrap();
    }
}

#[test]
fn skit_media_ready_clock_audio_and_drain_have_separate_boundaries() {
    let mut events = preparing_skit_voice();
    assert!(matches!(
        events.world.audio_commands.as_slice(),
        [AudioCommand::StopVoice]
    ));
    for tick in 1..=10 {
        events.step().unwrap();
        assert!(
            !events.main_finished(),
            "PlayVoice must await playback readiness"
        );
        assert_eq!(
            events.world.audio_commands.len(),
            1,
            "voice started before ready at {tick}"
        );
        assert_eq!(
            events
                .world
                .skit
                .as_ref()
                .unwrap()
                .media
                .as_ref()
                .unwrap()
                .position(tick),
            0
        );
    }
    events.step().unwrap();
    assert!(events.main_finished());
    assert!(matches!(
        events.world.audio_commands.as_slice(),
        [
            AudioCommand::StopVoice,
            AudioCommand::Named(NamedAudioCommand::Voice {
                sound, sample_rate: Some(32000), ..
            })
        ] if sound.as_str() == "audio/sounds/test/skit-line"
    ));
    events.step().unwrap();
    let media = events.world.skit.as_ref().unwrap().media.as_ref().unwrap();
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
    assert_eq!(
        events.world.audio_commands.len(),
        2,
        "audio starts only once"
    );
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
    let calls: &[(Call, &[i32])] = &[
        (
            Call::CreatePortrait,
            &[1, 1, 200, 200, -1, -1, 0, 255, 255, 255, 255, 1, -1],
        ),
        (
            Call::CreatePortrait,
            &[2, 1, 320, 180, -1, -1, 0, 255, 255, 255, 255, 1, -1],
        ),
        (Call::SetActorPosition, &[2, 420, 200, 0]),
        // The 375-unit spatial distance sets the speed for a 300-unit planar slide.
        (Call::MoveActor, &[1, -100, 200, 225, i32::MIN | 100]),
        (Call::MoveActor, &[2, 420, 420, 0, 2]),
        (Call::SetActorProperty, &[1, 15, -8]),
        (Call::SetActorProperty, &[2, 30, 75]),
        (Call::SetActorProperty, &[2, 31, 50]),
        (Call::GetActorProperty, &[2, 31]),
        (Call::YieldCommand, &[4, 1]),
        (Call::DespawnActor, &[1]),
    ];
    let mut events = runtime(
        program(&script(calls), &[0x20ff]),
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
    assert_eq!(portrait(&events, 1).position, [420., 200., 0.]);
    assert_eq!(portrait(&events, 1).drawn_position, [320., 180.]);
    assert_eq!(events.memory().read(0x20, Width::S32).unwrap(), 50);
    steps(&mut events, 1);
    assert_eq!(portrait(&events, 0).opacity, 247. / 255.);
    assert_eq!(portrait(&events, 1).scale, 0.75);
    assert_eq!(portrait(&events, 1).drawn_position, [420., 202.]);
    steps(&mut events, 39);
    assert_eq!(portrait(&events, 0).opacity, 0.);
    assert_eq!(portrait(&events, 0).drawn_position, [50., 200.]);
    assert_eq!(portrait(&events, 1).drawn_position, [420., 280.]);
    steps(&mut events, 40);
    assert_eq!(portrait(&events, 0).position, [-100., 200., 0.]);
    steps(&mut events, 1);
    assert!(!events.main_finished());
    steps(&mut events, 1);
    assert!(events.main_finished());
    assert_eq!(events.world.skit.as_ref().unwrap().portraits.len(), 1);
    assert_eq!(portrait(&events, 1).drawn_position, [420., 364.]);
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
    runtime(
        program(&script(&[(Call::PlayVoice, &[42])]), &[0x20ff]),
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
    steps(&mut events, 5);
    events.world.skit.as_mut().unwrap().media = None;
    steps(&mut events, 20);
    assert!(events.main_finished());
    assert!(matches!(
        events.world.audio_commands.as_slice(),
        [AudioCommand::StopVoice]
    ));
}

#[test]
fn cancelling_a_preparing_skit_does_not_start_audio_on_later_updates() {
    let mut events = preparing_skit_voice();
    steps(&mut events, 5);
    assert!(events.world.skit.as_ref().unwrap().media.is_some());
    assert!(matches!(
        events.world.audio_commands.as_slice(),
        [AudioCommand::StopVoice]
    ));

    events.cancel();
    events.world.audio_commands.clear();
    steps(&mut events, 6);

    assert_eq!(events.tick(), 11);
    assert!(
        events.world.audio_commands.is_empty(),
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
                let code = script(&[
                    (Call::AttachActorToMember, &[500, owner, slot]),
                    (Call::AttachActorToMember, &[500, owner, -1]),
                ]);
                let mut world = GameWorld::default();
                let body = character + 1000;
                let mut carrier = Actor::new(body, [0.; 3]);
                carrier.native_resource = Some(character);
                let mut prop = Actor::new(2000, [0.; 3]);
                prop.native_resource = Some(model.raw());
                world.insert_actor(owner, carrier);
                world.insert_actor(500, prop);
                let resources = ResourceLibrary {
                    models: [(
                        body,
                        ModelResource {
                            names: (0..8).map(|slot| format!("kk{slot:02}")).collect(),
                            ..Default::default()
                        },
                    )]
                    .into(),
                    ..Default::default()
                };
                let events = runtime(program(&code, &[0x20ff]), resources, world);
                let prop = &events.world.actors[&500];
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
            let code = script(&[(Call::AttachActorToMember, &[500, 100, 0])]);
            let mut world = GameWorld::default();
            world.insert_actor(100, Actor::new(character, [0.; 3]));
            world.insert_actor(500, Actor::new(resource, [0.; 3]));
            let resources = ResourceLibrary {
                models: [(
                    character,
                    ModelResource {
                        names: vec!["kk00".into()],
                        ..Default::default()
                    },
                )]
                .into(),
                ..Default::default()
            };
            let events = runtime(program(&code, &[0x20ff]), resources, world);
            let prop = &events.world.actors[&500];
            assert_eq!(prop.field_weapon, None, "model {resource}");
            let attachment = prop.attachment.as_ref().unwrap();
            assert_eq!(attachment.actor, 100);
            assert_eq!(attachment.bone, "kk00");
        }
    }
}

fn controlled_world() -> GameWorld {
    let mut world = GameWorld::default();
    world.input_enabled = true;
    world
}

#[test]
fn node_position_queries_and_setters_use_local_coordinates_and_preserve_rotation() {
    use resonance_content::animation::{Bone, Skeleton, Transform};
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
    let skeleton = Skeleton {
        bones: vec![
            Bone {
                name: "root".into(),
                parent: None,
                parent_transform: None,
                shadow_bounds: true,
                bind: Transform {
                    translation: [100.; 3],
                    ..Default::default()
                },
            },
            Bone {
                name: "section".into(),
                parent: Some(0),
                parent_transform: None,
                shadow_bounds: true,
                bind: Transform {
                    translation: [10.75, -20.5, 30.9],
                    ..Default::default()
                },
            },
        ],
    };
    let resources = ResourceLibrary {
        models: [(
            1,
            ModelResource {
                names: vec!["root".into(), "section".into()],
                attachments: ModelAttachments {
                    skeleton: Some(Arc::new(skeleton)),
                    ..Default::default()
                },
                ..Default::default()
            },
        )]
        .into(),
        ..Default::default()
    };
    let mut world = controlled_world();
    world.current_field =
        Some(resonance_content::field::document::Key::new("fields/scene-95").unwrap());
    world.insert_actor(1, Actor::new(1, [1000.; 3]));
    let mut events = runtime(program(&code, &[0x20ff]), resources, world);
    events.step().unwrap();
    let model = events.world.field_model_actor(1).unwrap();
    assert!(model.appearance.bone_adjustments.is_empty());
    for (case, &(_, _, expected)) in cases.iter().enumerate() {
        for (axis, value) in expected.into_iter().enumerate() {
            assert_eq!(
                events
                    .memory()
                    .read((0x100 + case * 12 + axis * 4) as u16, Width::S32)
                    .unwrap(),
                value
            );
        }
    }
    let adjustment = &events.world.actors[&1].appearance.bone_adjustments[&1];
    assert!(adjustment.translation.as_ref().unwrap().absolute);
    assert_eq!(adjustment.translation(events.tick()), [7., 8., 9.]);
    assert_eq!(adjustment.sample(events.tick()), [0., 90., 0.]);
}

fn interactive_effect(setup: &[u16], interaction: &[u16]) -> EventRuntime {
    let world = controlled_world();
    runtime(program(setup, interaction), Default::default(), world)
}

fn emitter(preset: i32, speed: i32, parameters: &[i32]) -> [i32; 18] {
    let mut args = [0; 18];
    args[0] = 500;
    args[5] = preset;
    args[7] = speed;
    args[8..8 + parameters.len()].copy_from_slice(parameters);
    args
}

fn enemy_resources() -> ResourceLibrary {
    ResourceLibrary {
        bindings: [(1, (ResourceKind::Model, 1))].into(),
        models: [(1, model([12, 36], 20))].into(),
        ..Default::default()
    }
}

#[test]
fn textured_emitters_require_their_images_before_creation() {
    for kind in [40, 70] {
        let setup = script(&[(Call::CreateEffectEmitter, &emitter(kind, 5, &[100, 40]))]);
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
        assert!(!events.world.actors[&500].visible);
    }
}

#[test]
fn projectiles_report_completion_to_the_waiting_script() {
    for (kind, parameters, phase) in [
        (10, vec![100, 40, 0, -400, 100, 0, 0, 0, 0, 100], 2),
        (37, vec![100, 34, 40, 0, 100, 0, 0, 0, 0, 100], 1),
        (61, vec![100, 40, 0, -400, 100, 0, 0, 0, 0, 100], 2),
        (66, vec![100, 40, 0, -400, 100, 0, 0, 0, 0, 100], 3),
        (56, vec![101, 20, 4, -4, 100, 0, 0], 2),
    ] {
        let setup = script(&[(Call::CreateEffectEmitter, &emitter(kind, 5, &parameters))]);
        let query = script(&[(Call::GetActorProperty, &[500, 33])]);
        let mut events = interactive_effect(&setup, &query);
        steps(&mut events, 20);
        assert!(events.trigger(42, true).unwrap());
        events.step().unwrap();
        assert_eq!(
            events.memory().read(0x20, Width::S32).unwrap(),
            phase,
            "emitter {kind}"
        );
        finish_effects(&mut events);
    }
}

#[test]
fn charged_light_waits_for_release_then_reports_completion() {
    let setup = script(&[(
        Call::CreateEffectEmitter,
        &emitter(58, 10, &[0, 100, 0, -5, 100]),
    )]);
    let launch = script(&[
        (Call::SetActorProperty, &[500, 33, 1]),
        (Call::YieldCommand, &[0, 20]),
        (Call::GetActorProperty, &[500, 33]),
    ]);
    let mut events = interactive_effect(&setup, &launch);
    steps(&mut events, 10);
    assert_eq!(events.world.actors[&500].position, [0.; 3]);
    assert!(events.trigger(42, true).unwrap());
    steps(&mut events, 25);
    assert_eq!(events.world.actors[&500].position, [100., 0., 0.]);
    assert_eq!(events.memory().read(0x20, Width::S32).unwrap(), 3);
    finish_effects(&mut events);
}

#[test]
fn staged_glow_can_restart_after_reporting_completion() {
    let setup = script(&[(Call::CreateEffectEmitter, &emitter(4, 0, &[]))]);
    let charge = script(&[
        (Call::SetActorProperty, &[500, 33, 1]),
        (Call::YieldCommand, &[0, 20]),
        (Call::GetActorProperty, &[500, 33]),
    ]);
    let mut events = interactive_effect(&setup, &charge);
    for _ in 0..2 {
        assert!(events.trigger(42, true).unwrap());
        steps(&mut events, 25);
        assert_eq!(events.memory().read(0x20, Width::S32).unwrap(), 2);
    }
}

#[test]
fn releasing_lights_reuses_existing_particles_and_eventually_finishes() {
    for (args, release) in [
        (
            emitter(65, 5, &[100, 12, 10, 10, 0, 100, 0, 500, 0, 100]),
            2,
        ),
        (
            emitter(68, 5, &[100, 12, 10, 10, 0, 100, 0, 500, 0, 100]),
            2,
        ),
        (emitter(73, 200, &[101, 50, 15, 15, 0, 20, 200, 0, 2]), 1),
    ] {
        let setup = script(&[(Call::CreateEffectEmitter, &args)]);
        let release = script(&[(Call::SetActorProperty, &[500, 33, release])]);
        let resources = ResourceLibrary {
            rising_light_destination: Some([500., 0., 100.]),
            ..Default::default()
        };
        let mut events = runtime(program(&setup, &release), resources, controlled_world());
        steps(&mut events, 30);
        let ids: std::collections::BTreeSet<_> = events.world.billboards.keys().copied().collect();
        assert!(!ids.is_empty());
        assert!(events.trigger(42, true).unwrap());
        for _ in 0..180 {
            events.step().unwrap();
            assert!(events.world.billboards.keys().all(|id| ids.contains(id)));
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
            let setup = script(&[
                (Call::CreateEffectEmitter, &args),
                (Call::SetActorProperty, &[500, 33, phase]),
            ]);
            let remove = script(&[
                (Call::SetActorProperty, &[500, 122, cleanup]),
                (Call::DespawnActor, &[500]),
            ]);
            let mut events = interactive_effect(&setup, &remove);
            steps(&mut events, 9);
            assert!(!events.world.billboards.is_empty());
            assert!(events.trigger(42, true).unwrap());
            steps(&mut events, 4);
            assert_eq!(
                events.world.billboards.is_empty(),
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
    let setup = script(&[(Call::CreateEffectEmitter, &input)]);
    let query = script(&[(Call::GetActorProperty, &[500, 33])]);
    let mut events = runtime(
        program(&setup, &query),
        enemy_resources(),
        controlled_world(),
    );
    steps(&mut events, 4);
    assert!(!events.world.actors[&500].visible);
    assert!(!events.world.model_particles.is_empty());
    assert!(events.trigger(42, true).unwrap());
    events.step().unwrap();
    assert_eq!(events.memory().read(0x20, Width::S32).unwrap(), 2);
    finish_effects(&mut events);
}

#[test]
fn genis_fireball_travels_and_its_trail_finishes_after_the_emitter_is_removed() {
    const FLIGHT: u32 = 80;
    let mut input = emitter(51, 0, &[100, FLIGHT as i32]);
    input[1..4].copy_from_slice(&[100, 60, 40]);
    let cast = script(&[(Call::CreateEffectEmitter, &input)]);
    let cancel = script(&[(Call::DespawnActor, &[input[0]])]);
    let mut events = interactive_effect(&cast, &cancel);
    steps(&mut events, FLIGHT / 2);
    let midpoint = events.world.actors[&input[0]].position;
    let near = |position: [f32; 3], target: [f32; 3]| {
        position
            .into_iter()
            .zip(target)
            .all(|(a, b)| (a - b).abs() < 0.01)
    };
    assert!(near(midpoint, [50., 30., 20.]));
    assert!(
        events
            .world
            .billboards
            .values()
            .any(|p| p.position[0] > midpoint[0])
    );
    assert!(
        events
            .world
            .billboards
            .values()
            .any(|p| p.alpha(events.tick()) < f32::from(p.rgba[3]))
    );
    steps(&mut events, FLIGHT / 2);
    assert!(near(events.world.actors[&input[0]].position, [0.; 3]));
    finish_effects(&mut events);

    let mut events = interactive_effect(&cast, &cancel);
    steps(&mut events, 5);
    assert!(!events.world.billboards.is_empty());
    assert!(events.trigger(42, true).unwrap());
    events.step().unwrap();
    assert!(!events.world.actors.contains_key(&input[0]));
    steps(&mut events, 2);
    assert!(!events.world.billboards.is_empty());
    finish_effects(&mut events);

    let extend = script(&[(Call::SetActorProperty, &[input[0], 114, 200])]);
    let mut events = interactive_effect(&cast, &extend);
    steps(&mut events, FLIGHT);
    assert!(events.trigger(42, true).unwrap());
    finish_effects(&mut events);
    assert!(near(events.world.actors[&input[0]].position, [0.; 3]));
}

#[test]
fn script_can_enable_and_disable_a_pushable_model_after_spawn() {
    let mut world = GameWorld::default();
    world.insert_actor(5000, Actor::new(267, [0.; 3]));
    let main = script(&[
        (Call::SetActorProperty, &[5000, 19, 3]),
        (Call::GetActorProperty, &[5000, 19]),
    ]);
    let child = script(&[(Call::SetActorProperty, &[5000, 19, 2])]);
    let mut events = runtime(program(&main, &child), Default::default(), world);
    assert_eq!(events.memory().read(0x20, Width::S32).unwrap(), 1);
    assert!(events.world.actors[&5000].pushable);
    assert_eq!(events.world.actors[&5000].radius, 50.);
    events.world.input_enabled = true;
    assert!(events.trigger(42, true).unwrap());
    events.step().unwrap();
    assert_eq!(events.memory().read(0x20, Width::S32).unwrap(), 1);
    assert!(!events.world.actors[&5000].pushable);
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
        let mut world = GameWorld::default();
        world.controlled_actor = 1;
        world.input_enabled = true;
        world.insert_actor(1, actor);
        let resources = ResourceLibrary {
            models: [(1, model([slot], 30))].into(),
            ..Default::default()
        };
        let main = script(&[(Call::MoveActor, &[1, 0, -100, 0, speed])]);
        let mut events = runtime(program(&main, &[0x20ff]), resources, world);
        events.step().unwrap();
        let animation = events.world.actors[&1].animation.as_ref().unwrap();
        assert_eq!(animation.source, AnimationSource::Model);
        assert_eq!(animation.resource, 1);
        assert_eq!(animation.slot, slot);
    }
}

#[test]
#[ignore = "requires locally cooked party definitions; no devices"]
fn battle_rules_survive_saves_and_are_captured_when_an_encounter_starts() {
    let data = Arc::new(common::session(&asset_root()));
    let mut world = controlled_world();
    world.party = Some(party::Party::new(&data, Default::default()).unwrap());
    let setup = script(&[
        (Call::ConfigureBattleRules, &[0, 0x1234]),
        (Call::ConfigureBattleRules, &[1, 0x20]),
        (Call::ConfigureBattleRules, &[2, 2]),
        (Call::ConfigureBattleRules, &[3, -25]),
        (Call::ConfigureBattleRules, &[4, 50]),
        (Call::ConfigureBattleRules, &[5, -1]),
    ]);
    let battle = script(&[
        (Call::ConfigureBattleRules, &[5, -1]),
        (Call::StartBattleSimple, &[30, 79, 0]),
    ]);
    let mut events = runtime(
        program(&setup, &battle),
        ResourceLibrary {
            library: data.namespace.clone(),
            session_data: Some(data),
            ..Default::default()
        },
        world,
    );
    let expected = battle::Rules {
        modifiers: 0x1234,
        disabled_commands: 0x20,
        coliseum: true,
        attack_adjustment: -25,
        defense_adjustment: 50,
        intelligence_adjustment: -1,
    };
    let saved = serde_json::to_vec(events.world.party.as_ref().unwrap()).unwrap();
    events.world.party = Some(serde_json::from_slice(&saved).unwrap());
    assert_eq!(events.world.party.as_ref().unwrap().battle_rules, expected);
    assert!(events.trigger(42, true).unwrap());
    events.step().unwrap();
    assert_eq!(events.memory().read(0x20, Width::S32).unwrap(), -1);
    let request = events.world.battle_request.as_ref().unwrap();
    events.world.party.as_mut().unwrap().battle_rules = Default::default();
    assert_eq!(request.rules, expected);
}

#[test]
#[ignore = "requires locally cooked party definitions; no devices"]
fn short_battle_command_waits_for_and_returns_the_real_outcome() {
    let data = common::session(&asset_root());
    for (flags, outcome, defeat) in [
        (0, battle::Outcome::Victory, battle::DefeatPolicy::GameOver),
        (
            1,
            battle::Outcome::Defeat,
            battle::DefeatPolicy::ResumeEvent,
        ),
    ] {
        let mut world = GameWorld::default();
        world.party = Some(party::Party::new(&data, Default::default()).unwrap());
        let code = script(&[
            (Call::StartBattleSimple, &[30, 79, flags]),
            (Call::SetEventBit, &[123]),
        ]);
        let resources = ResourceLibrary {
            library: data.namespace.clone(),
            session_data: Some(Arc::new(data.clone())),
            ..Default::default()
        };
        let library = data.namespace.as_ref().unwrap();
        let mut events = runtime(program(&code, &[0x20ff]), resources, world);
        let request = events.world.battle_request.clone().unwrap();
        assert_eq!(
            request.setup,
            native_formation(library, 30, 79, defeat).unwrap()
        );
        steps(&mut events, 3);
        assert!(!events.world.event_flags.contains(&123));
        request.complete(outcome).unwrap();
        events.world.battle_request = None;
        events.step().unwrap();
        assert_eq!(
            events.memory().read(0x20, Width::S32).unwrap(),
            outcome as i32
        );
        assert_eq!(
            events.memory().read(0x24, Width::S32).unwrap(),
            outcome as i32
        );
        assert!(!events.world.event_flags.contains(&123));
        events.step().unwrap();
        assert!(events.world.event_flags.contains(&123));
    }
}

#[test]
#[ignore = "requires locally cooked party definitions; no devices"]
fn empty_slots_in_party_reunion_do_not_abort_the_event() {
    let session = Arc::new(common::session(&asset_root()));
    let mut party = party::Party::new(&session, Default::default()).unwrap();
    party.formation = [1, 4]
        .map(|id| session.namespace.as_ref().unwrap().native_key(id).unwrap())
        .into();
    let mut world = GameWorld::default();
    world.party = Some(party);
    let resources = ResourceLibrary {
        library: session.namespace.clone(),
        session_data: Some(session.clone()),
        ..Default::default()
    };
    let lookup = runtime(
        program(&script(&[(Call::FindPartyMember, &[0x10007])]), &[0x20ff]),
        resources.clone(),
        world,
    );
    let empty = lookup.memory().read(0x20, Width::S32).unwrap();
    assert_eq!(empty, 0);
    let mut world = lookup.world;
    for (operation, args, expected) in [
        (Call::SetCharacterCostume, vec![empty, -1], 0),
        (Call::SetCharacterCostume, vec![empty, 0], 0),
        (Call::RemovePartyMember, vec![empty], 1),
    ] {
        let events = runtime(
            program(&script(&[(operation, &args)]), &[0x20ff]),
            resources.clone(),
            world,
        );
        assert_eq!(events.memory().read(0x20, Width::S32).unwrap(), expected);
        world = events.world;
    }
    let setup = script(&[
        (Call::AddPartyMember, &[2]),
        (Call::AddPartyMember, &[0]),
        (Call::AddPartyMember, &[3]),
        (Call::AddPartyMember, &[0]),
        (Call::AddPartyMember, &[9]),
        (Call::AddPartyMember, &[0]),
        (Call::SetEventBit, &[123]),
    ]);
    let events = runtime(program(&setup, &[0x20ff]), resources, world);
    let party = events.world.party.as_ref().unwrap();
    assert_eq!(
        party.formation,
        [1, 4, 2, 3, 9].map(|id| session
            .namespace
            .as_ref()
            .unwrap()
            .native_key::<resonance_content::characters::Entry>(id)
            .unwrap())
    );
    assert_eq!(
        party.field_leader,
        Some(session.namespace.as_ref().unwrap().native_key(1).unwrap())
    );
    assert_eq!(events.memory().read(0x20, Width::S32).unwrap(), 1);
    assert!(events.world.event_flags.contains(&123));
}

#[test]
#[ignore = "requires locally cooked party definitions; no devices"]
fn rebuilding_the_party_restores_its_leader_before_returning_field_control() {
    let resources = modeled_party_resources();
    let session = resources.session_data.as_ref().unwrap();
    let library = resources.library.as_ref().unwrap().clone();
    let owners: [resonance_content::characters::Key; 2] =
        [1, 4].map(|id| library.native_key(id).unwrap());
    let mut party = party::Party::new(session, Default::default()).unwrap();
    party.formation = owners.to_vec();
    party.field_leader = Some(owners[1].clone());
    let mut world = GameWorld::default();
    world.party = Some(party);
    world.controlled_actor = 1;
    let body = resources
        .costume_model(
            &world
                .party
                .as_ref()
                .unwrap()
                .member(&owners[0])
                .unwrap()
                .costume,
        )
        .unwrap();
    let mut actor = Actor::new(body, [20., 30., 40.]);
    actor.character = Some(owners[0].clone());
    actor.party_member = true;
    world.insert_actor(1, actor);
    let setup = script(&[
        (Call::RemovePartyMember, &[1]),
        (Call::RemovePartyMember, &[4]),
        (Call::AddPartyMember, &[0]),
        (Call::AddPartyMember, &[3]),
        (Call::AddPartyMember, &[1]),
        (Call::SelectPartyMember, &[CONTROLLED_ACTOR]),
        (Call::SetEventBit, &[123]),
    ]);
    let events = runtime(program(&setup, &[0x20ff]), resources, world);
    let party = events.world.party.as_ref().unwrap();
    assert_eq!(
        party.formation,
        [3, 1].map(|id| library
            .native_key::<resonance_content::characters::Entry>(id)
            .unwrap())
    );
    assert_eq!(party.field_leader, Some(library.native_key(3).unwrap()));
    assert_eq!(events.world.controlled_actor, 3);
    assert_eq!(events.world.actors[&3].position, [20., 30., 40.]);
    assert!(events.world.event_flags.contains(&123));
}

#[test]
fn scripted_enemy_reaction_returns_the_previous_mode_and_reads_its_current_value() {
    let main = script(&[
        (
            Call::SpawnEnemyActor,
            &[90, 0, 0, 50, 0, 0, 0, 2, 4, 42, 1, 0, 1, 1, 600, 0],
        ),
        (Call::SetActorProperty, &[90, 54, -1]),
        (Call::SetActorProperty, &[90, 56, 5]),
        (Call::SetActorProperty, &[90, 56, 13]),
    ]);
    let resources = enemy_resources();
    let child = script(&[(Call::GetActorProperty, &[90, 56])]);
    let mut events = runtime(program(&main, &child), resources, GameWorld::default());
    assert_eq!(events.memory().read(0x20, Width::S32).unwrap(), 5);
    assert_eq!(
        events.world.actors[&90]
            .enemy
            .as_ref()
            .unwrap()
            .stun_effect(),
        Some(effect::StunEffect::Lightning)
    );
    events.world.input_enabled = true;
    assert!(events.trigger(42, true).unwrap());
    events.step().unwrap();
    assert_eq!(events.memory().read(0x20, Width::S32).unwrap(), 13);
}

#[test]
fn offscreen_enemies_finish_scripted_moves_and_onscreen_enemies_patrol_during_block_grips() {
    let setup = script(&[
        (
            Call::SpawnEnemyActor,
            &[90, 0, 0, 5000, 1000, 0, 0, 2, 4, 42, 1, 3, 0, 0, 600, 0],
        ),
        (Call::SetActorProperty, &[90, 67, 3]),
    ]);
    let move_actor = script(&[
        (Call::MoveActor, &[90, 5010, 1000, 0, 2]),
        (Call::GetActorProperty, &[90, 67]),
    ]);
    let mut camera = camera::CameraRig::default();
    camera.current_mut().target = [0., 1000., 0.];
    camera.target = camera.current().target;
    let mut world = controlled_world();
    world.field_camera = Some(camera);
    let mut events = runtime(program(&setup, &move_actor), enemy_resources(), world);
    let actor = events.world.actors.get_mut(&90).unwrap();
    actor.path.count = 1;
    actor.path.points[0] = [5100., 1000., 0.];
    steps(&mut events, 10);
    assert_eq!(events.world.actors[&90].position, [5000., 1000., 0.]);
    assert!(events.trigger(42, true).unwrap());
    steps(&mut events, 7);
    assert_eq!(events.memory().read(0x20, Width::S32).unwrap(), 1);
    assert_eq!(events.world.actors[&90].position, [5010., 1000., 0.]);
    events.world.input_enabled = false;
    events.world.grabbed_block = Some(5000);
    steps(&mut events, 5);
    assert_eq!(events.world.actors[&90].position, [5010., 1000., 0.]);

    let actor = events.world.actors.get_mut(&90).unwrap();
    actor.position = [0., 1000., 0.];
    actor.path.points[0] = [100., 1000., 0.];
    steps(&mut events, 5);
    let during_grip = events.world.actors[&90].position;
    assert!(during_grip[0] > 0.);
    events.world.mapped_input_disabled = true;
    steps(&mut events, 5);
    assert_eq!(events.world.actors[&90].position, during_grip);

    events.world.grabbed_block = None;
    events.world.mapped_input_disabled = false;
    steps(&mut events, 5);
    assert_eq!(events.world.actors[&90].position, during_grip);
    events.world.input_enabled = true;
    steps(&mut events, 5);
    assert!(events.world.actors[&90].position[0] > during_grip[0]);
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
        let mut world = GameWorld::default();
        world.actors.insert(102, Actor::empty([0.; 3]));
        let main = script(&[
            (Call::SetActorProperty, &[102, 45, mode + 8]),
            (Call::GetActorProperty, &[102, 45]),
        ]);
        let events = runtime(program(&main, &[0x20ff]), ResourceLibrary::default(), world);
        assert_eq!(events.memory().read(0x20, Width::S32).unwrap(), mode);
        let blend = events.world.actors[&102].blend.unwrap();
        assert_eq!(blend.particle_override(), particle_modes[mode as usize]);
    }

    // On Steam the script can change the emitter without replacing the
    // intrinsic model blend of the same actor.
    let mut world = GameWorld::default();
    let mut wing = Actor::empty([0.; 3]);
    wing.set_wings(resonance_events::WingStyle::Layered);
    world.actors.insert(102, wing);
    let main = script(&[
        (Call::SetActorProperty, &[102, 45, 2]),
        (Call::GetActorProperty, &[102, 45]),
    ]);
    let resources = ResourceLibrary {
        particle_only_actor_blend: true,
        ..Default::default()
    };
    let events = runtime(program(&main, &[0x20ff]), resources, world);
    assert_eq!(events.memory().read(0x20, Width::S32).unwrap(), 2);
    assert_eq!(events.world.actors[&102].blend, Some(Blend::Additive));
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
        let main = script(&[
            (
                Call::SpawnEnemyActor,
                &[90, 0, 0, 50, 0, 0, 0, 2, 4, 42, 1, 1, 2, 0, 600, 0],
            ),
            (Call::SetActorProperty, &[90, property, value]),
        ]);
        let resources = enemy_resources();
        let query = script(&[(Call::GetActorProperty, &[90, property])]);
        let mut events = runtime(program(&main, &query), resources, GameWorld::default());
        assert_eq!(events.memory().read(0x20, Width::S32).unwrap(), previous);
        let actor = events.world.actors.get_mut(&90).unwrap();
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
        assert!(events.trigger(42, true).unwrap());
        events.step().unwrap();
        assert_eq!(events.memory().read(0x20, Width::S32).unwrap(), stored);
        if property == 26 {
            steps(&mut events, 10);
            assert!(events.world.actors[&90].position[0] >= 70.);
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
            let main = script(&[
                (
                    Call::SpawnEnemyActor,
                    &[90, 0, 0, 50, 0, 0, 0, 2, 4, 42, 1, 0, 1, 1, 600, 0],
                ),
                (Call::SetActorProperty, &[90, 54, -1]),
            ]);
            let child = script(&[(Call::SetActorProperty, &[90, 54, replacement])]);
            let resources = enemy_resources();
            let mut events = runtime(program(&main, &child), resources, GameWorld::default());
            events.world.input_enabled = true;
            let enemy = events
                .world
                .actors
                .get_mut(&90)
                .unwrap()
                .enemy
                .as_mut()
                .unwrap();
            enemy.pause_ticks = duration;
            enemy.reaction = effect;
            events.step().unwrap();
            let enemy = events.world.actors[&90].enemy.as_ref().unwrap();
            let remaining = enemy.pause_ticks;
            assert!((duration - 1..=duration).contains(&remaining));
            assert!(events.trigger(42, true).unwrap());
            events.step().unwrap();
            assert_eq!(
                events.memory().read(0x20, Width::S32).unwrap(),
                i32::from(remaining - 1)
            );
            for _ in 0..duration {
                events.step().unwrap();
            }
            let enemy = events.world.actors[&90].enemy.as_ref().unwrap();
            assert_eq!(enemy.pause_ticks, replacement as i16);
            assert_eq!(enemy.stun_effect().is_some(), replacement != 0);
        }
    }
}

#[test]
fn enemy_pause_property_retains_negative_values_and_counts_down_positive_values() {
    for (value, expected) in [(-1, -1), (2, 2)] {
        let main = script(&[
            (
                Call::SpawnEnemyActor,
                &[90, 0, 0, 50, 0, 0, 0, 2, 4, 42, 1, 0, 1, 1, 600, 0],
            ),
            (Call::SetActorProperty, &[90, 54, value]),
            (Call::GetActorProperty, &[90, 54]),
        ]);
        let resources = enemy_resources();
        let mut world = GameWorld::default();
        world.input_enabled = true;
        let mut events = runtime(program_kind(&main, &[0x20ff], 0), resources, world);
        assert_eq!(events.memory().read(0x20, Width::S32).unwrap(), expected);
        let initial = events.world.actors[&90].position;
        assert!(!events.contact_enemy(90).unwrap());
        for _ in 0..2 {
            events.step().unwrap();
            assert_eq!(events.world.actors[&90].position, initial);
        }
        if expected < 0 {
            steps(&mut events, 60);
            assert_eq!(events.world.actors[&90].position, initial);
            assert_eq!(
                i32::from(events.world.actors[&90].enemy.as_ref().unwrap().pause_ticks),
                -1
            );
            assert!(!events.contact_enemy(90).unwrap());
        } else {
            assert_eq!(
                events.world.actors[&90].enemy.as_ref().unwrap().pause_ticks,
                0
            );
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
    let mut world = GameWorld::default();
    world.party = Some(party::Party::new(data, Default::default()).unwrap());
    let code = script(&[
        (Call::ChangeItemCount, &[7, 220]),
        (Call::ChangeItemCount, &[7, -1]),
        (Call::ChangeItemCount, &[7, -200]),
    ]);
    let events = runtime(program(&code, &[0x20ff]), resources, world);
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
        let mut world = GameWorld::default();
        world.party = Some(party.clone());
        if let Some(party_member) = party_member {
            let mut actor = Actor::new(1, [0.; 3]);
            actor.character = Some(owner.clone());
            actor.party_member = party_member;
            world.insert_actor(42, actor);
        }
        let events = runtime(program.clone(), resources.clone(), world);
        assert_eq!(events.memory().read(0x20, Width::S32).unwrap(), expected);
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
    let mut world = GameWorld::default();
    world.party = Some(party);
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
    let events = runtime(program(&code, &[0x20ff]), resources, world);
    assert_eq!(events.world.party_actor(&owner).unwrap(), Some(4));
    assert_eq!(
        events
            .world
            .party_actor(&menu_source::character(3))
            .unwrap(),
        Some(3)
    );
    assert_eq!(events.world.actors[&4].target_heading, 180.);
    assert!(!events.world.actors[&1043].party_member);
    let attached = events.world.actors[&1043].attachment.as_ref().unwrap();
    assert_eq!((attached.actor, attached.bone.as_str()), (4, "hand"));
    for slot in [4, 1043] {
        let actor = &events.world.actors[&slot];
        assert_eq!(actor.character.as_ref(), Some(&owner));
        assert_eq!(actor.model_resource(), Some(model));
    }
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
        let mut bytes: Vec<_> = [4, 0, (4 + code.len()) as u16, 0]
            .into_iter()
            .chain(code)
            .flat_map(u16::to_be_bytes)
            .collect();
        bytes.extend(4_u32.to_be_bytes());
        bytes.extend(encoded);
        bytes.push(0);

        let mut actor = Actor::new(9, [0.; 3]);
        actor.appearance.model = Some(0);
        let resources = ResourceLibrary {
            joint_mappings: std::sync::Arc::new(
                [("Bone_sebone03".into(), "spine-03".into())].into(),
            ),
            models: [
                (
                    9,
                    ModelResource {
                        names: vec!["root".into(), "coat".into(), name.into()],
                        ..Default::default()
                    },
                ),
                (
                    actor.model_resource().unwrap(),
                    ModelResource {
                        names: vec!["root".into(), name.into()],
                        ..Default::default()
                    },
                ),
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
        assert_eq!(events.memory().read(0x100, Width::S32).unwrap(), 1);
        let attachment = events.world.actors[&10].attachment.as_ref().unwrap();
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
    let mut bytes: Vec<_> = [4, 0, (4 + code.len()) as u16, 0]
        .into_iter()
        .chain(code)
        .flat_map(u16::to_be_bytes)
        .collect();
    bytes.extend(4_u32.to_be_bytes());
    bytes.extend(b"Bone_sebone03\0");
    let resources = ResourceLibrary {
        joint_mappings: std::sync::Arc::new([("Bone_sebone03".into(), "spine-03".into())].into()),
        models: [(
            7,
            ModelResource {
                names: vec!["root".into(), "SPINE-03".into()],
                ..Default::default()
            },
        )]
        .into(),
        ..Default::default()
    };
    let mut world = GameWorld::default();
    world.current_field =
        Some(resonance_content::field::document::Key::new("fields/node-warning").unwrap());
    world.insert_actor(9, Actor::new(7, [0.; 3]));
    let events = runtime(Arc::new(Program::decode(&bytes).unwrap()), resources, world);
    assert_eq!(events.memory().read(0x100, Width::S32).unwrap(), -1);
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
    let resources = ResourceLibrary {
        models: [(
            7,
            ModelResource {
                names: vec!["BONE_SEBONE03".into(), "bone_sebone03".into()],
                ..Default::default()
            },
        )]
        .into(),
        ..Default::default()
    };
    let mut world = GameWorld::default();
    world.insert_actor(9, Actor::new(7, [0.; 3]));
    let events = runtime(Arc::new(Program::decode(&bytes).unwrap()), resources, world);
    assert_eq!(events.memory().read(0x100, Width::S32).unwrap(), -1);
    assert_eq!(events.world.warnings.len(), 1);
}

#[test]
#[ignore = "requires the retail costume and model catalogues"]
fn original_costumes_round_trip_each_characters_own_selectors() {
    use resonance_content::{appearance, characters, field::document, resources::NativeBindings};
    use symphonia_script_vm::NativeAssetResolver;
    let library = resonance_content::library::Library::open(&asset_root(), &[]).unwrap();
    let models = library
        .document::<NativeBindings<document::Model>>(document::MODELS)
        .unwrap();
    let resources = ResourceLibrary {
        library: Some(library.clone()),
        ..Default::default()
    };
    for character in 1..=9 {
        let owner = library.native_key::<characters::Entry>(character).unwrap();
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
    owner: &resonance_content::characters::Key,
    outfits: &[(
        u32,
        &resonance_content::costumes::Key,
        &resonance_content::field::document::ModelKey,
    )],
) -> (tempfile::TempDir, resonance_content::library::Library) {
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
    use resonance_content::{costumes, field::document, resources::Key, session::SessionData};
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
    let change_script = script(&[(Call::SetCharacterCostume, &[4, 255])]);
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
    let current_costume = |events: &EventRuntime| {
        events
            .world
            .party
            .as_ref()
            .unwrap()
            .member(&owner)
            .unwrap()
            .costume
            .clone()
    };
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
    steps(&mut events, 3);
    assert_eq!(
        events.tick(),
        tick,
        "cold preparation does not advance the scene"
    );
    assert!(!events.main_finished());
    assert_eq!(events.memory().read(0x20, Width::S32).unwrap(), 0);
    assert_eq!(current_costume(&events), original);
    assert_eq!(events.world.actors[&4].model_resource(), Some(base_handle));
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
    events.step().unwrap();
    assert!(events.main_finished());
    let asset = |key: &Key<costumes::Entry>| {
        NativeValue::Asset(symphonia_script::authored::AssetReference {
            family: "costume".into(),
            key: key.as_str().into(),
        })
    };
    let resident = start(events.resources(), direct.clone());
    assert!(resident.main_finished());
    assert!(resident.world.resource_requests.is_empty());
    for events in [&events, &resident] {
        assert_eq!(
            events.memory().read_value(0x20, Width::S32).unwrap(),
            asset(&original)
        );
        assert_eq!(events.world.actors[&4].resource, Some(base_handle));
        assert_eq!(
            events.world.actors[&4].model_resource(),
            Some(variant_handle)
        );
        assert_eq!(events.world.actors[&4].appearance.hidden_nodes, [38].into());
        assert_eq!(
            events.world.actors[&40].model_resource(),
            Some(base_handle),
            "a same-owner cameo retains its declared body"
        );
        assert!(events.world.actors[&40].appearance.hidden_nodes.is_empty());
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
        code.extend(script(&[(Call::SetCharacterCostume, &[4, costume])]));
        let (mut world, mut memory) = saved_world(&events);
        world.controlled_actor = 4;
        memory.write_value(0x100, Width::S32, &body).unwrap();
        let mut scene = EventRuntime::with_state(
            program(&code, &[0x20ff]),
            Arc::new(events.resources().clone()),
            world,
            memory,
        )
        .unwrap();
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
        let actor = &cameo.world.actors[&id];
        assert_eq!(actor.model_resource(), Some(base_handle), "{call:?}");
        assert!(actor.appearance.hidden_nodes.is_empty(), "{call:?}");
    }
    let mut member = Vec::new();
    spawn(&mut member, 4, Call::SpawnActor, 5, 8);
    let dressed = change(member.clone(), ResourceLibrary::asset(&owner), 0);
    assert_eq!(dressed.world.actors[&4].model_resource(), Some(base_handle));
    member.extend(body_arg);
    member.push(0x2000 | Call::SetPlayerModel as u16);
    let restored = change(member, ResourceLibrary::asset(&base), 255);
    assert_eq!(
        restored.world.actors[&4].model_resource(),
        Some(variant_handle)
    );
    let (world, memory) = saved_world(&events);
    let restored = EventRuntime::with_state(
        program(&script(&[(Call::SetCharacterCostume, &[4, -1])]), &[0x20ff]),
        Arc::new(events.resources().clone()),
        world,
        memory,
    )
    .unwrap();
    assert_eq!(
        restored.memory().read_value(0x20, Width::S32).unwrap(),
        asset(&selected)
    );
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
        assert_eq!(
            cancelled.world.actors[&4].model_resource(),
            Some(base_handle)
        );
        assert!(
            cancelled.world.actors[&4]
                .appearance
                .hidden_nodes
                .is_empty()
        );
    }
}

#[test]
fn ex_gem_query_returns_the_equipped_skill_and_updates_only_write_the_slot() {
    use resonance_content::session::SessionData;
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
    let mut world = GameWorld::default();
    world.party = Some(party::Party::new(&session, Default::default()).unwrap());
    let resources = ResourceLibrary {
        library: Some(library),
        session_data: Some(session),
        ..Default::default()
    };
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
    let mut events = runtime(program(&code, &[0x20ff]), resources, world);
    assert_eq!(events.memory().read(0x100, Width::S32).unwrap(), 1);
    assert_eq!(events.memory().read(0x104, Width::S32).unwrap(), 1);
    let error = format!("{:#}", events.step().unwrap_err());
    assert!(error.contains("EX skill does not match gem"), "{error}");
    let member = &events.world.party.as_ref().unwrap().members[0];
    assert_eq!(member.ex_gems, [1, 0, 0, 0]);
    assert_eq!(member.ex_skills, [Some(skill), None, None, None]);
}

#[test]
#[ignore = "requires locally cooked party definitions; no devices"]
fn script_collection_and_character_changes_survive_save_without_stale_shortcuts() {
    let files = common::files(&asset_root());
    let data = Arc::new(resonance_content::session::SessionData::load(&files).unwrap());
    let library = files.library().unwrap().clone();
    let resources = ResourceLibrary {
        library: Some(library),
        session_data: Some(data.clone()),
        text: Arc::new(resonance_content::session::GameText::load(&files).unwrap()),
        ..Default::default()
    };
    let native = |selector| symphonia_script_vm::NativeValue::Scalar(selector);
    let owner = resources
        .key::<resonance_content::characters::Entry>(&native(5))
        .unwrap();
    let first = resources
        .key::<resonance_content::characters::Entry>(&native(1))
        .unwrap();
    let second = resources
        .key::<resonance_content::characters::Entry>(&native(2))
        .unwrap();
    let arte = resources
        .key::<resonance_content::arte::document::Entry>(&native(139))
        .unwrap();
    let title = resources
        .key::<resonance_content::titles::Entry>(&native(262))
        .unwrap();
    let recipe = resources
        .key::<resonance_content::cooking::Recipe>(&native(0))
        .unwrap();
    let figurine = resources
        .key::<resonance_content::figurine::Figurine>(&native(50))
        .unwrap();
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
    let setup = script(&[
        (Call::ConfigureFigurine, &[0, 50]),
        (Call::RecipeProficiency, &[1, 0, 3]),
        (Call::LearnTitle, &[262]),
        (Call::SetEquippedTitle, &[2, 262]),
        (Call::ForgetTitle, &[262]),
        (Call::ForgetTechnique, &[5, 139]),
        (Call::GetTitle, &[2, 0]),
    ]);
    let mut world = GameWorld::default();
    world.party = Some(party);
    let events = runtime(program(&setup, &[0x20ff]), resources, world);
    assert_eq!(
        events.memory().read_value(0x20, Width::S32).unwrap(),
        symphonia_script_vm::NativeValue::Asset(symphonia_script::authored::AssetReference {
            family: "title".into(),
            key: title.as_str().into()
        })
    );
    let restored = reload(
        &events,
        &script(&[(Call::HasTechnique, &[5, 139])]),
        &[0x20ff],
    );
    assert_eq!(restored.memory().read(0x20, Width::S32).unwrap(), 0);
    let party = restored.world.party.as_ref().unwrap();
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
    use resonance_content::{figurine, session::SessionData};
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
    let mut world = GameWorld::default();
    world.party = Some(party::Party::new(&session, Default::default())?);
    let resources = ResourceLibrary {
        library: Some(library),
        session_data: Some(session),
        ..Default::default()
    };
    let code = script(&[
        (Call::ConfigureFigurine, &[0, 327]),
        (Call::ConfigureFigurine, &[0, 328]),
        (Call::ConfigureFigurine, &[0, 296]),
    ]);
    let events = runtime(program(&code, &[0x20ff]), resources, world);
    let restored = reload(&events, &script(&[(Call::FieldSystem, &[5, 0])]), &[0x20ff]);
    let party = restored.world.party.as_ref().unwrap();
    assert_eq!(party.figurine_reserved_flags, [327].into());
    assert_eq!(party.figurines, [key].into());
    assert!(party.figurine_book_complete);
    Ok(())
}

#[test]
#[ignore = "requires locally cooked party definitions; no devices"]
fn collection_services_track_discovery_and_preserve_awarded_completion() {
    use symphonia_script_vm::NativeValue;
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
    let monster = resources
        .key::<resonance_content::monster::Monster>(&NativeValue::Scalar(29))
        .unwrap();
    let figurine = resources
        .key::<resonance_content::figurine::Figurine>(&NativeValue::Scalar(50))
        .unwrap();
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
    let calls: &[(Call, &[i32], i32)] = &[
        (Call::FieldSystem, &[2, group], 1),
        (Call::ConfigureMonsterKnowledge, &[29, 63], 0),
        (Call::FieldSystem, &[2, group], 0),
        (Call::FieldSystem, &[4, 0], 1),
        (Call::ConfigureMonsterKnowledge, &[29, 0], 63),
        (Call::FieldSystem, &[4, 0], 0),
        (Call::FieldSystem, &[7, 0], 1),
        (Call::ConfigureMonsterKnowledge, &[29, 2], 0),
        (Call::ConfigureMonsterKnowledge, &[29, -1], 2),
        (Call::FieldSystem, &[2, group], 0),
        (Call::ConfigureFigurine, &[0, 50], 0),
        (Call::FieldSystem, &[5, 0], 1),
        (Call::FieldSystem, &[8, 0], 1),
        (Call::FieldSystem, &[9, 1], 0),
        (Call::FieldSystem, &[6, 0], 1),
        (Call::FieldSystem, &[9, 0], 1),
        (Call::FieldSystem, &[6, 0], 0),
        (Call::FieldSystem, &[10, 1], 1),
        (Call::FieldSystem, &[11, 1], 1),
        (Call::FieldSystem, &[1, 0], 9876),
        (Call::GetReplaySkit, &[-1], skits.preview_order.len() as i32),
        (Call::GetReplaySkit, &[0], 0),
        (Call::GetReplaySkit, &[skits.preview_order.len() as i32], -1),
        (Call::GetReplaySkit, &[-2], -1),
    ];
    let mut code = Vec::new();
    for (i, (call, args, _)) in calls.iter().enumerate() {
        native(&mut code, *call, args);
        code.extend([
            0x3000,
            0x1200,
            0x100 + i as u16 * 4,
            0x1200,
            0x20,
            0x3010,
            0x3000,
        ]);
    }
    code.push(0x20ff);
    let mut world = GameWorld::default();
    world.party = Some(party);
    world.played_ticks = 9876;
    let first_skit = ResourceLibrary::asset(&skits.preview_order[0]);
    let events = runtime(
        program(&code, &[0x20ff]),
        ResourceLibrary {
            skits: Some(Arc::new(skits)),
            ..resources
        },
        world,
    );
    for (i, (call, args, expected)) in calls.iter().enumerate() {
        let expected = if *call == Call::GetReplaySkit && *args == [0] {
            first_skit.clone()
        } else {
            NativeValue::Scalar(*expected)
        };
        assert_eq!(
            events
                .memory()
                .read_value(0x100 + i as u16 * 4, Width::S32)
                .unwrap(),
            expected,
            "{call:?} {args:?}"
        );
    }
    let restored = reload(&events, &[0x20ff], &[0x20ff]);
    let party = restored.world.party.as_ref().unwrap();
    assert!(party.monster_book_complete && party.figurine_book_complete);
    assert!(!party.monsters[&monster].seen);
    assert!(party.monsters[&monster].scanned);
}

#[test]
#[ignore = "requires locally cooked party definitions; no devices"]
fn skit_prompt_control_survives_save_and_follows_control_handoff() {
    let disable = script(&[(Call::FieldSystem, &[21, 0])]);
    let mut events = party_runtime(&disable, &[0x20ff]);
    assert_eq!(events.memory().read(0x20, Width::S32).unwrap(), -1);
    events = reload(&events, &[0x20ff], &[0x20ff]);
    assert!(
        events
            .world
            .party
            .as_ref()
            .unwrap()
            .travel
            .skit_prompts_disabled
    );
    let enable = script(&[(Call::FieldSystem, &[21, 1])]);
    events = reload(&events, &enable, &[0x20ff]);
    assert_eq!(events.memory().read(0x20, Width::S32).unwrap(), 0);
    assert!(
        !events
            .world
            .party
            .as_ref()
            .unwrap()
            .travel
            .skit_prompts_disabled
    );
    for mode in [1, 0] {
        let handoff = script(&[(Call::ReturnFieldControl, &[mode])]);
        events = reload(&events, &handoff, &[0x20ff]);
        steps(&mut events, 11);
        assert!(events.player_has_control());
        assert_eq!(
            events
                .world
                .party
                .as_ref()
                .unwrap()
                .travel
                .skit_prompts_disabled,
            mode == 1
        );
    }
}

#[test]
#[ignore = "requires locally cooked party definitions; no devices"]
fn field_countdown_runs_during_pause_and_reentry_preserves_countdown_and_conditions() {
    const CONDITIONS: i32 = 100;
    const KNOCKED_OUT: u32 = 0x8000_0000;
    const PARALYSIS: u32 = 0x80;
    const STATUS: i32 = (KNOCKED_OUT | PARALYSIS) as i32;
    let setup = script(&[
        (Call::SetFieldCountdown, &[4]),
        (Call::SetRingTimer, &[9]),
        (Call::ResetFieldTicks, &[]),
        (Call::ResetScenarioTicks, &[]),
        (Call::SetActorProperty, &[1, CONDITIONS, STATUS]),
        (Call::DisableMappedInput, &[]),
        (Call::GetFieldCountdown, &[]),
        (Call::YieldCommand, &[0, 2]),
        (Call::GetFieldCountdown, &[]),
    ]);
    let query = script(&[(Call::GetFieldCountdown, &[])]);
    let mut events = party_runtime(&setup, &query);
    assert_eq!(events.memory().read(0x20, Width::S32).unwrap(), 4);
    events.step().unwrap();
    events.step().unwrap();
    // Scripts read the countdown before the common frame's decrement.
    assert_eq!(events.memory().read(0x20, Width::S32).unwrap(), 3);
    let travel = &events.world.party.as_ref().unwrap().travel;
    assert_eq!((travel.field_ticks, travel.scenario_ticks), (0, 2));
    let read_conditions = script(&[
        (Call::EnableMappedInput, &[]),
        (Call::GetActorProperty, &[1, CONDITIONS]),
    ]);
    let mut restored = reload(&events, &read_conditions, &query);
    assert_eq!(restored.memory().read(0x20, Width::S32).unwrap(), STATUS);
    assert_eq!(
        restored.world.party.as_ref().unwrap().travel.scenario_ticks,
        2
    );
    assert_eq!(
        restored
            .world
            .party
            .as_ref()
            .unwrap()
            .travel
            .field_countdown,
        2
    );
    assert_eq!(restored.world.party.as_ref().unwrap().travel.ring_timer, 9);
    for _ in 0..3 {
        restored.step().unwrap();
    }
    assert!(restored.trigger(42, true).unwrap());
    restored.step().unwrap();
    assert_eq!(restored.memory().read(0x20, Width::S32).unwrap(), 0);
}

#[test]
fn anchored_followers_stay_centred_across_movement_and_can_be_released() {
    const PLAYER: i32 = 1;
    const FOLLOWER: i32 = 2;
    const BEHAVIOR: i32 = 34;
    let follow = script(&[(
        Call::SetActorProperty,
        &[
            FOLLOWER,
            BEHAVIOR,
            i32::from(Behavior::AnchoredToPlayer.code()),
        ],
    )]);
    let release = script(&[(Call::SetActorProperty, &[FOLLOWER, BEHAVIOR, 0])]);
    let mut world = controlled_world();
    world.controlled_actor = PLAYER;
    // Update the follower first to catch a one-frame lag behind the player.
    world.insert_actor(FOLLOWER, Actor::new(1, [30., -20., 5.]));
    world.insert_actor(PLAYER, Actor::new(1, [0.; 3]));
    let mut events = runtime(program(&follow, &release), Default::default(), world);
    events.step().unwrap();
    assert_eq!(
        events.world.actors[&FOLLOWER].autonomy.unwrap().behavior,
        Behavior::AnchoredToPlayer
    );
    assert_eq!(events.world.actors[&FOLLOWER].position, [0.; 3]);

    // Block controls and moving scenery can displace the player before the
    // scheduler starts. Their movement must not accumulate follower separation.
    for position in [[10., 20., 30.], [25., -60., 80.], [4., 2., 1.]] {
        events.world.actors.get_mut(&PLAYER).unwrap().position = position;
        events.step().unwrap();
        assert_eq!(events.world.actors[&FOLLOWER].position, position);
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
        assert_eq!(events.world.actors[&FOLLOWER].position, position);
    }

    // A cutscene may move followers separately, then hold their final pose.
    events.world.input_enabled = false;
    events.world.actors.get_mut(&FOLLOWER).unwrap().position = [50., 60., 70.];
    events.step().unwrap();
    assert_eq!(events.world.actors[&FOLLOWER].position, [50., 60., 70.]);
    events.world.input_enabled = true;
    events.step().unwrap();
    assert_eq!(
        events.world.actors[&FOLLOWER].position,
        events.world.actors[&PLAYER].position
    );

    assert!(events.trigger(42, true).unwrap());
    events.step().unwrap();
    let released = events.world.actors[&FOLLOWER].position;
    move_player(&mut events, [100., 200., 300.]);
    assert_eq!(events.world.actors[&FOLLOWER].position, released);
}

#[test]
fn movement_behavior_changes_resume_chasing_and_grab_queries_follow_live_blocks() {
    const FRAGMENT: i32 = 2;
    const BLOCK: i32 = 3101;
    const BEHAVIOR: i32 = 34;
    const GRABBED_BLOCK: i32 = 53;
    let setup = script(&[(
        Call::SetActorProperty,
        &[FRAGMENT, BEHAVIOR, i32::from(Behavior::ChasePlayer.code())],
    )]);
    // This property always reads the controlled player's block, regardless of target.
    let query = script(&[(Call::GetActorProperty, &[FRAGMENT, GRABBED_BLOCK])]);
    let mut world = GameWorld::default();
    world.controlled_actor = 1;
    world.input_enabled = true;
    world.insert_actor(1, Actor::new(1, [0., -100., 0.]));
    let mut fragment = Actor::new(1, [100., 0., 0.]);
    fragment.autonomy = Some(Autonomy::new(Behavior::Stationary, 3., fragment.position));
    world.insert_actor(FRAGMENT, fragment);
    let mut block = Actor::new(1, [300., 0., 0.]);
    block.pushable = true;
    world.insert_actor(BLOCK, block);
    world.grabbed_block = Some(BLOCK);
    let mut events = runtime(program(&setup, &query), Default::default(), world);
    // Chasing includes short random idle intervals.
    steps(&mut events, 60);
    let position = events.world.actors[&FRAGMENT].position;
    assert!(position[0] < 100. && position[1] < 0., "{position:?}");
    assert!(events.trigger(42, true).unwrap());
    events.step().unwrap();
    assert_eq!(events.memory().read(0x20, Width::S32).unwrap(), BLOCK);
    events.world.actors.remove(&BLOCK);
    assert!(events.trigger(42, true).unwrap());
    events.step().unwrap();
    assert_eq!(events.memory().read(0x20, Width::S32).unwrap(), 0);
}

fn finish_effects(events: &mut EventRuntime) {
    steps(events, 600);
    for _ in 0..60 {
        events.step().unwrap();
        assert!(
            events.world.billboards.is_empty()
                && events.world.model_particles.is_empty()
                && events.world.refractions.is_empty(),
            "effect did not stay finished"
        );
    }
}

#[test]
fn fire_keeps_emitting_with_changed_size_after_a_phase_write() {
    let setup = script(&[(Call::CreateEffectEmitter, &emitter(0, 0, &[60]))]);
    let change = script(&[
        (Call::SetActorProperty, &[500, 113, 120]),
        (Call::SetActorProperty, &[500, 33, 2]),
    ]);
    let mut events = interactive_effect(&setup, &change);
    steps(&mut events, 8);
    let largest = events
        .world
        .billboards
        .values()
        .map(|p| p.size[0])
        .fold(0., f32::max);
    assert!(largest > 0.);
    assert!(events.trigger(42, true).unwrap());
    let changed = events.tick();
    steps(&mut events, 8);
    assert!(
        events
            .world
            .billboards
            .values()
            .any(|p| p.born > changed && p.size[0] > largest)
    );
}

#[test]
fn travelling_effect_arrives_and_leaves_a_finite_tail() {
    for (kind, color) in [(46, 52), (46, 108), (47, 52), (47, 108), (47, 109)] {
        let resources = ResourceLibrary {
            bindings: [(100, (ResourceKind::Model, 100))].into(),
            models: [(100, model([], 1))].into(),
            ..Default::default()
        };
        let setup = script(&[(
            Call::CreateEffectEmitter,
            &[
                500, 0, 0, 0, 100, kind, 0, 30, color, 75, 25, -35, 120, 0, 0, 0, 0, 0,
            ],
        )]);
        let remove = script(&[(Call::DespawnActor, &[500])]);
        let mut world = controlled_world();
        for (index, color) in world.effect_palette.0.iter_mut().enumerate() {
            *color = [index as u8; 4];
        }
        let mut events = runtime(program(&setup, &remove), resources, world);
        for _ in 0..30 {
            events.step().unwrap();
            if events.world.actors[&500].position == [120., 0., 0.] {
                break;
            }
        }
        assert_eq!(events.world.actors[&500].position, [120., 0., 0.]);
        assert_eq!(events.world.model_particles.is_empty(), kind != 46);
        assert!(!events.world.billboards.is_empty());
        for particle in events.world.billboards.values() {
            if kind == 47 && color == 108 {
                assert!([104, 88, 76, 92, 80, 100, 96].contains(&particle.rgba[0]));
            } else {
                assert_eq!(particle.rgba[0], color as u8);
            }
        }
        assert!(events.trigger(42, true).unwrap());
        events.step().unwrap();
        assert_eq!(events.world.model_particles.is_empty(), kind != 46);
        finish_effects(&mut events);
    }
}

#[test]
fn stationary_charge_stops_moving_but_keeps_glowing() {
    let setup = script(&[(
        Call::CreateEffectEmitter,
        &emitter(19, 0, &[0, 2, 0, 25, 40, 0, 0]),
    )]);
    let remove = script(&[(Call::DespawnActor, &[500])]);
    let mut events = runtime(
        program(&setup, &remove),
        ResourceLibrary::default(),
        controlled_world(),
    );
    for _ in 0..20 {
        events.step().unwrap();
    }
    let stopped = events.world.actors[&500].position;
    assert_ne!(stopped, [0.; 3]);
    for _ in 0..20 {
        events.step().unwrap();
        assert_eq!(events.world.actors[&500].position, stopped);
        assert!(!events.world.billboards.is_empty());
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
        let setup = script(&[(Call::CreateEffectEmitter, &arguments)]);
        let release = script(&[(Call::SetActorProperty, &[500, 33, release])]);
        let mut events = interactive_effect(&setup, &release);
        steps(&mut events, 2);
        assert!(!events.world.billboards.is_empty());
        assert!(events.trigger(42, true).unwrap());
        steps(&mut events, 10);
        assert!(!events.world.billboards.is_empty());
        finish_effects(&mut events);
    }
}

#[test]
fn emitter_removal_obeys_the_current_tail_policy() {
    for (initial, changed, survives) in [(0, 1, false), (1, 0, true)] {
        let setup = script(&[
            (
                Call::CreateEffectEmitter,
                &emitter(38, 10, &[101, 500, 8, 300, 75, 0, 0, 0, initial]),
            ),
            (Call::SetActorProperty, &[500, 33, 2]),
        ]);
        let remove = script(&[
            (Call::SetActorProperty, &[500, 121, changed]),
            (Call::DespawnActor, &[500]),
        ]);
        let mut events = interactive_effect(&setup, &remove);
        events.step().unwrap();
        assert!(!events.world.billboards.is_empty());
        assert!(events.trigger(42, true).unwrap());
        events.step().unwrap();
        steps(&mut events, 2);
        assert_eq!(!events.world.billboards.is_empty(), survives);
        assert_eq!(!events.world.refractions.is_empty(), survives);
        if survives {
            let owned: Vec<_> = events
                .world
                .billboards
                .iter()
                .filter_map(|(&id, particle)| (particle.owner == Some(500)).then_some(id))
                .collect();
            assert!(!owned.is_empty());
            let restart = script(&[(Call::CreateEffectEmitter, &emitter(16, 0, &[0, 100, 0]))]);
            let remove = script(&[(Call::DespawnActor, &[500])]);
            events = runtime(
                program(&restart, &remove),
                ResourceLibrary::default(),
                events.world,
            );
            assert!(events.trigger(42, true).unwrap());
            steps(&mut events, 3);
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
    let setup = script(&[(Call::CreateEffectEmitter, &emitter(22, 0, &[]))]);
    let query = script(&[(Call::GetActorProperty, &[500, 33])]);
    let mut events = interactive_effect(&setup, &query);
    let mut shook = false;
    for _ in 0..300 {
        events.step().unwrap();
        shook |= events
            .world
            .field_camera
            .as_ref()
            .is_some_and(|c| c.shake.offset != [0.; 2]);
    }
    assert!(shook);
    assert_eq!(
        events.world.field_camera.as_ref().unwrap().shake.offset,
        [0.; 2]
    );
    assert!(events.world.billboards.is_empty() && events.world.refractions.is_empty());
    assert!(events.trigger(42, true).unwrap());
    events.step().unwrap();
    assert_eq!(events.memory().read(0x20, Width::S32).unwrap(), 3);

    let remove = script(&[(Call::DespawnActor, &[500])]);
    let mut events = interactive_effect(&setup, &remove);
    steps(&mut events, 50);
    assert_ne!(
        events.world.field_camera.as_ref().unwrap().shake.offset,
        [0.; 2]
    );
    assert!(events.trigger(42, true).unwrap());
    steps(&mut events, 10);
    assert!(!events.world.actors.contains_key(&500));
    assert_eq!(
        events.world.field_camera.as_ref().unwrap().shake.offset,
        [0.; 2]
    );
}

#[test]
fn actor_exit_wait_removes_the_departing_actor_after_motion() {
    for wait in [4, 6] {
        for distance in [0, 100] {
            let setup = script(&[
                (Call::MoveActor, &[80, distance, 0, 0, 20]),
                (Call::YieldCommand, &[wait, 80]),
                (Call::SetEventBit, &[42]),
            ]);
            let mut world = controlled_world();
            world.insert_actor(80, Actor::new(1, [0.; 3]));
            let mut events = runtime(program(&setup, &[0x20ff]), Default::default(), world);
            if distance > 0 {
                events.step().unwrap();
                assert!(events.world.actors.contains_key(&80));
                assert!(!events.world.event_flags.contains(&42));
            }
            steps(&mut events, 10);
            assert!(events.world.event_flags.contains(&42));
            assert_eq!(events.world.actors.contains_key(&80), wait == 4);
        }
    }
}

#[test]
fn controlled_actor_wait_finishes_the_vertical_motion_before_resuming() {
    for wait in [4, 6] {
        let setup = script(&[
            (Call::MoveActor, &[CONTROLLED_ACTOR, 0, 0, -100, 20]),
            (Call::YieldCommand, &[wait, CONTROLLED_ACTOR]),
            (Call::SetEventBit, &[42]),
        ]);
        let mut world = GameWorld::default();
        world.controlled_actor = 7;
        let mut actor = Actor::new(7, [0.; 3]);
        actor.grounded = false;
        world.insert_actor(7, actor);
        let mut events = runtime(program(&setup, &[0x20ff]), Default::default(), world);
        for _ in 0..6 {
            events.step().unwrap();
            assert!(!events.world.event_flags.contains(&42));
        }
        events.step().unwrap();
        assert!(events.world.event_flags.contains(&42));
        assert_eq!(events.world.actors[&7].position, [0., 0., -100.]);
    }
}

#[test]
fn rheaird_crash_debris_moves_without_spinning_and_expires() {
    for kind in 52..=54 {
        let setup = script(&[(
            Call::CreateEffectObject,
            &[
                kind, 162, 4618, -950, 158, 50, -2, 100, 261, 25, 255, 0, 33, 0,
            ],
        )]);
        let mut events = runtime(
            program(&setup, &[0x20ff]),
            Default::default(),
            Default::default(),
        );
        let debris = events.world.billboards[&1].clone();
        events.step().unwrap();
        assert_eq!(events.world.billboards[&1].position, debris.position);
        events.step().unwrap();
        let moved = &events.world.billboards[&1];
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
            events.step().unwrap();
        }
        assert!(events.world.billboards.is_empty());
    }
}

#[test]
fn scattering_particles_preserve_dark_blending_and_release_expanding_rings() {
    use resonance_events::effect::Blend;
    for phase in 0..=2 {
        for override_blend in [false, true] {
            let args = emitter(13, 8, &[32, 25, 25, 10, 15, 600, 150]);
            let mode = [500, 33, phase];
            let mut calls = vec![
                (Call::CreateEffectEmitter, args.as_slice()),
                (Call::SetActorProperty, mode.as_slice()),
            ];
            if override_blend {
                calls.push((Call::SetActorProperty, &[500, 45, 0]));
            }
            let mut events = interactive_effect(&script(&calls), &[0x20ff]);
            for (index, color) in events.world.effect_palette.0.iter_mut().enumerate() {
                *color = [index as u8; 4];
            }
            steps(&mut events, 3);
            let mut counts = [0; 2];
            for particle in events.world.billboards.values() {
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
            let mut calls = vec![(Call::CreateEffectEmitter, args.as_slice())];
            if scripted_appearance {
                calls.extend([
                    (Call::SetActorProperty, [500, 45, 2].as_slice()),
                    (Call::SetActorProperty, [500, 8, 91].as_slice()),
                    (Call::SetActorProperty, [500, 42, 17].as_slice()),
                ]);
            }
            let mut events = interactive_effect(&script(&calls), &[0x20ff]);
            events.step().unwrap();
            assert_eq!(events.world.billboards.len(), count);
            let expected = if scripted_appearance {
                Some(Blend::Subtractive)
            } else if kind == 14 && parameters[9] == 1 {
                Some(Blend::Alpha)
            } else {
                None
            };
            for particle in events.world.billboards.values() {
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
        let setup = script(&[(Call::CreateEffectEmitter, &arguments)]);
        let release = script(&[
            (Call::SetActorProperty, &[500, 33, 1]),
            (Call::YieldCommand, &[0, 30]),
            (Call::DespawnActor, &[500]),
        ]);
        let mut events = interactive_effect(&setup, &release);
        steps(&mut events, 30);
        assert!(!events.world.billboards.is_empty());
        assert!(events.trigger(42, true).unwrap());
        events.step().unwrap();
        steps(&mut events, 30);
        steps(&mut events, 2);
        assert!(!events.world.actors.contains_key(&500));
        assert!(!events.world.billboards.is_empty());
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
        let mut events =
            interactive_effect(&script(&[(Call::CreateEffectEmitter, &args)]), &[0x20ff]);
        events.step().unwrap();
        let (&id, particle) = events
            .world
            .billboards
            .iter()
            .find(|(_, p)| recipe.is_none_or(|r| p.recipe == r))
            .unwrap();
        let distance = |p: [f32; 3]| p.iter().map(|v| v * v).sum::<f32>();
        let start = distance(particle.position);
        steps(&mut events, 20);
        assert!(distance(events.world.billboards[&id].position) < start);
        finish_effects(&mut events);
    }
}

#[test]
fn crystal_sparks_spread_during_travel_and_scatter_faster_on_release() {
    // HOL_D03's crystal handoff: palette, glow, spark size, lifetime, speed.
    let setup = script(&[
        (
            Call::CreateEffectEmitter,
            &emitter(49, 0, &[73, 50, 5, 50, 25]),
        ),
        (Call::MoveActor, &[500, 200, 0, 0, 2]),
    ]);
    let release = script(&[
        (Call::SetActorProperty, &[500, 33, 1]),
        (Call::YieldCommand, &[0, 20]),
        (Call::DespawnActor, &[500]),
    ]);
    let mut events = interactive_effect(&setup, &release);
    steps(&mut events, 5);
    let (&id, spark) = events
        .world
        .billboards
        .iter()
        .find(|(_, p)| p.recipe == 7 && p.lifetime == 51)
        .unwrap();
    let position = spark.position;
    let center = events.world.actors[&500].position;
    let distance = |a: [f32; 3], b: [f32; 3]| {
        a.into_iter()
            .zip(b)
            .map(|(a, b)| (a - b).powi(2))
            .sum::<f32>()
            .sqrt()
    };
    steps(&mut events, 10);
    assert!((distance(events.world.billboards[&id].position, position) - 2.5).abs() < 0.001);
    assert!(distance(events.world.actors[&500].position, center) > 10.);

    assert!(events.trigger(42, true).unwrap());
    steps(&mut events, 2);
    let born = events
        .world
        .billboards
        .values()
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
    steps(&mut events, 10);
    for (id, position) in burst {
        assert!((distance(events.world.billboards[&id].position, position) - 25.).abs() < 0.001);
    }
    finish_effects(&mut events);
}

#[test]
fn seal_blessing_descends_then_releases_an_expanding_sphere() {
    let mut args = emitter(31, -2, &[35, 20, 300, 1, 1, 50, 50, 255, -15, 20]);
    args[1..4].copy_from_slice(&[200, 300, 100]);
    let release = script(&[(Call::SetActorProperty, &[500, 33, 2])]);
    let mut events = interactive_effect(&script(&[(Call::CreateEffectEmitter, &args)]), &release);
    steps(&mut events, 30);
    let center = events.world.actors[&500].position;
    assert!(center[2] < 100.);
    assert!(events.world.billboards.is_empty());
    events.trigger(42, true).unwrap();
    steps(&mut events, 5);
    assert!(
        events
            .world
            .billboards
            .values()
            .all(|p| p.position == center && p.size[0] > 0.)
    );
    assert!(!events.world.billboards.is_empty());
    steps(&mut events, 30);
    assert!(events.world.billboards.is_empty());
}

#[test]
fn attached_trails_track_the_camera_without_following_a_replacement_emitter() {
    let setup = script(&[(
        Call::CreateEffectEmitter,
        &emitter(55, 0, &[98, 15, 15, 0, 50, 0, 25, 5]),
    )]);
    let replacement = script(&[
        (Call::DespawnActor, &[500]),
        (
            Call::CreateEffectEmitter,
            &emitter(55, 0, &[98, 60, 15, 0, 50, 0, 25, 5]),
        ),
    ]);
    let mut events = interactive_effect(&setup, &replacement);
    let mut camera = camera::CameraRig::default();
    camera.cameras[0].follow = true;
    camera.cameras[0].axes = [false; 3];
    camera.cameras[0].actor = 500;
    events.world.field_camera = Some(camera);
    while events.world.billboards.is_empty() {
        events.step().unwrap();
        assert!(events.tick() < 60, "aura did not emit");
    }
    for eye in [[100., 0., 50.], [0., 100., 50.]] {
        events.world.field_camera.as_mut().unwrap().cameras[0].position = eye;
        events.step().unwrap();
        let expected = [-eye[0] / 100. * 15., -eye[1] / 100. * 15., 0.];
        assert!(
            events
                .world
                .billboards
                .values()
                .all(|p| p.position == expected)
        );
    }
    let tails: Vec<_> = events.world.billboards.keys().copied().collect();
    assert!(events.trigger(42, true).unwrap());
    steps(&mut events, 2);
    for id in tails {
        assert_eq!(events.world.billboards[&id].position, [0., -15., 0.]);
    }
}

#[test]
fn aura_offset_changes_only_new_glows() {
    let setup = script(&[(Call::CreateEffectEmitter, &emitter(28, 0, &[33, 15]))]);
    let change = script(&[(Call::SetActorProperty, &[500, 114, 60])]);
    let mut events = interactive_effect(&setup, &change);
    let mut camera = camera::CameraRig::default();
    camera.cameras[0].follow = true;
    camera.cameras[0].axes = [false; 3];
    camera.cameras[0].actor = 500;
    camera.cameras[0].position = [100., 0., 50.];
    events.world.field_camera = Some(camera);
    steps(&mut events, 2);
    let (&id, glow) = events
        .world
        .billboards
        .iter()
        .max_by_key(|(_, p)| p.born)
        .unwrap();
    assert_eq!(glow.position, [-15., 0., 0.]);
    assert!(events.trigger(42, true).unwrap());
    steps(&mut events, 2);
    assert_eq!(events.world.billboards[&id].position, [-15., 0., 0.]);
    assert!(
        events
            .world
            .billboards
            .values()
            .any(|p| p.position == [-60., 0., 0.])
    );
    events.world.field_camera.as_mut().unwrap().cameras[0].position = [0., 100., 50.];
    events.step().unwrap();
    assert_eq!(events.world.billboards[&id].position, [0., -15., 0.]);
}

#[test]
fn falling_particles_show_their_birth_pose_and_preserve_a_scripted_rotation() {
    let change = script(&[(Call::SetEffectProperty, &[1, 143, 0])]);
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
        assert_eq!(events.world.billboards[&1].rotation, [0.; 3]);
        assert!(events.trigger(42, true).unwrap());
        events.step().unwrap();
        let particle = &events.world.billboards[&1];
        assert_eq!(particle.position, [0., 0., 100.]);
        assert_ne!(particle.rotation[2], 0.);
        assert_ne!(events.world.random_state, seed);
        events.step().unwrap();
        assert_eq!(events.world.billboards[&1].rotation[2], 0.);
        assert!(events.world.billboards[&1].position[2] < 100.);
        events.step().unwrap();
        assert_eq!(events.world.billboards[&1].rotation[2], 0.2);
    }
}

#[test]
fn changing_a_fading_particles_opacity_resumes_from_the_new_value() {
    let setup = script(&[(
        Call::CreateEffectObject,
        &[0, 90, 0, 0, 0, 0, 0, 0, 0, 10, 255, 0, 0, 0],
    )]);
    let change = script(&[(Call::SetEffectProperty, &[1, 128, 200])]);
    let mut events = interactive_effect(&setup, &change);
    steps(&mut events, 70);
    assert!(events.world.billboards[&1].alpha(events.tick()) < 200.);
    assert!(events.trigger(42, true).unwrap());
    steps(&mut events, 2);
    assert_eq!(events.world.billboards[&1].alpha(events.tick()), 200.);
    events.step().unwrap();
    assert_eq!(events.world.billboards[&1].alpha(events.tick()), 192.);
}

#[test]
fn particle_fade_decreases_until_the_particle_expires() {
    let setup = script(&[
        (
            Call::CreateEffectObject,
            &[0, 6, 0, 0, 0, 0, 0, 0, 0, 10, 20, 0, 0, 0],
        ),
        (Call::SetEffectProperty, &[1, 146, 8]),
    ]);
    let mut events = runtime(
        program(&setup, &[0x20ff]),
        Default::default(),
        Default::default(),
    );
    let lifetime = events.world.billboards[&1].lifetime;
    let mut previous = 20.;
    for _ in 0..lifetime + 1 {
        events.step().unwrap();
        if let Some(particle) = events.world.billboards.get(&1) {
            let alpha = particle.alpha(events.tick());
            assert!((0. ..=previous).contains(&alpha));
            previous = alpha;
        }
    }
    assert!(previous < 20.);
    assert!(events.world.billboards.is_empty());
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
        let code = script(&[(Call::Atan2Degrees, &[y, x])]);
        let events = runtime(
            program(&code, &[0x20ff]),
            Default::default(),
            Default::default(),
        );
        assert_eq!(events.memory().read(0x20, Width::S32).unwrap(), expected);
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
        let mut world = GameWorld::default();
        world.actors.insert(1, Actor::new(1, [0.; 3]));
        world.actors.insert(2, Actor::new(1, position));
        let code = script(&[(Call::MeasureActorGeometry, &[0, 1, second])]);
        let events = runtime(program(&code, &[0x20ff]), Default::default(), world);
        assert_eq!(events.memory().read(0x20, Width::S32).unwrap(), expected);
    }
}

#[test]
fn actor_geometry_resolves_attachments_without_changing_script_coordinates() {
    use resonance_content::animation::{Bone, Skeleton, Transform};
    let resources = ResourceLibrary {
        models: [(
            1,
            ModelResource {
                names: vec!["root".into()],
                attachments: ModelAttachments {
                    skeleton: Some(Arc::new(Skeleton {
                        bones: vec![Bone {
                            name: "root".into(),
                            parent: None,
                            parent_transform: None,
                            shadow_bounds: true,
                            bind: Transform::default(),
                        }],
                    })),
                    ..Default::default()
                },
                ..Default::default()
            },
        )]
        .into(),
        ..Default::default()
    };
    let mut world = GameWorld::default();
    world.actors.insert(1, Actor::empty([0.; 3]));
    world.actors.insert(10, Actor::new(1, [300., 0., 400.]));
    let mut attached = Actor::empty([0.; 3]);
    attached.attachment = Some(Attachment {
        actor: 10,
        bone: "root".into(),
    });
    world.actors.insert(2, attached);
    world.controlled_actor = 2;
    let queries: [(Call, &[i32], i32); 7] = [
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
    let events = runtime(program(&code, &[0x20ff]), resources, world);
    for (index, &(_, _, expected)) in queries.iter().enumerate() {
        assert_eq!(
            events
                .memory()
                .read(0x100 + index as u16 * 4, Width::S32)
                .unwrap(),
            expected
        );
    }
}

#[test]
fn scaled_square_root_preserves_the_native_units_and_signed_domain() {
    for (sample, expected) in [(2250, 1500), (250_000, 15_811), (0, 0), (-1000, -1000)] {
        let code = script(&[(Call::ScaledSquareRoot, &[sample])]);
        let events = runtime(
            program(&code, &[0x20ff]),
            Default::default(),
            Default::default(),
        );
        assert_eq!(events.memory().read(0x20, Width::S32).unwrap(), expected);
    }
}

#[test]
fn feedback_expires_on_the_simulation_clock_and_stops_on_scene_cancel() {
    let setup = script(&[
        (Call::ShakeCamera, &[10, 0, 2]),
        (Call::RumbleController, &[0, 2, 1]),
    ]);
    let mut events = runtime(
        program(&setup, &[0x20ff]),
        Default::default(),
        Default::default(),
    );
    assert_eq!(
        events.world.rumble.unwrap().remaining(events.tick()),
        Some(2)
    );
    events.step().unwrap();
    assert_eq!(
        events.world.rumble.unwrap().remaining(events.tick()),
        Some(1)
    );
    events.step().unwrap();
    assert_eq!(
        events.world.rumble.unwrap().remaining(events.tick()),
        Some(0)
    );
    events.step().unwrap();
    assert_eq!(
        events.world.field_camera.as_ref().unwrap().shake.offset,
        [0.; 2]
    );
    events.world.rumble = Some(rumble::Rumble::new(0, -1, true, events.tick()).unwrap());
    events.cancel();
    assert!(events.world.rumble.is_none());
}

#[test]
fn bone_scale_tweens_from_bind_pose_and_survives_other_controller_commands() {
    const ACTOR: i32 = 1;
    const MODEL: u32 = 9;
    let setup = script(&[
        (
            Call::ConfigureActorBoneScale,
            &[CONTROLLED_ACTOR, 2, 0, 0, 100, 200, 4],
        ),
        (
            Call::ConfigureActorBoneTranslation,
            &[ACTOR, 2, 0, 0, 50, 0, 1],
        ),
        (Call::ConfigureActorAttachment, &[ACTOR, 2, 0, 0, 0, 90, 1]),
    ]);
    let mut world = GameWorld::default();
    world.controlled_actor = ACTOR;
    world.insert_actor(ACTOR, Actor::new(MODEL, [0.; 3]));
    let resources = ResourceLibrary {
        models: [(
            MODEL,
            ModelResource {
                names: vec!["Seal".into()],
                ..Default::default()
            },
        )]
        .into(),
        ..Default::default()
    };
    let events = runtime(program(&setup, &[0x20ff]), resources, world);
    let adjustment = &events.world.actors[&ACTOR].appearance.bone_adjustments[&2];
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
    let mut world = GameWorld::default();
    world.current_field =
        Some(resonance_content::field::document::Key::new("fields/scene-95").unwrap());
    world.insert_actor(5, Actor::new(5, [0.; 3]));
    let mut resources = blinking_models(&[5]);
    resources.models.get_mut(&5).unwrap().names = vec!["neck".into(), "head".into()];
    resources.blink.as_mut().unwrap().frames = vec![1, 2];
    let code = script(&[
        (Call::YieldCommand, &[0, 1]),
        (Call::ConfigureActorHeadNeck, &[5, 0, 1, 160, 0, 0, 4]),
        (Call::ConfigureActorBoneTranslation, &[5, 1, 1, 80, 0, 0, 4]),
        (Call::ConfigureActorBoneScale, &[5, 1, 1, 600, 100, 100, 4]),
        (Call::YieldCommand, &[0, 1]),
        (Call::ConfigureActorAttachment, &[5, 1, 1, 60, 0, 0, 2]),
        (Call::ConfigureActorAttachment, &[5, 1, 1, 0, 0, 0, 2]),
        (Call::ConfigureActorBoneTranslation, &[5, 1, 1, 0, 0, 0, 2]),
        (Call::ConfigureActorBoneScale, &[5, 1, 1, 100, 100, 100, 2]),
    ]);
    let mut events = runtime(program(&code, &[0x20ff]), resources, world);
    events.step().unwrap();
    let model = events.world.field_model_actor(5).unwrap();
    assert!(model.appearance.bone_adjustments.is_empty());
    assert_eq!(
        events.eye_frame(model).unwrap(),
        events.world.actors[&5].appearance.eyes.unwrap().frame,
        "turning the head must keep the current blink frame"
    );
    for (neck, head, scale) in [(20., 20., 3.), (40., 10., 2.), (60., 0., 1.), (80., 0., 1.)] {
        events.step().unwrap();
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
        let setup = script(&[
            (
                Call::CreateParticle,
                &[RECIPE, 4, 0, 0, 10, 1, 0, 0, 20, 100, -10, 0, 0],
            ),
            (Call::SetEffectProperty, &[1, GROWTH, 200]),
        ]);
        let resources = ResourceLibrary {
            particles: [(RECIPE, ParticleKind::Glow)].into(),
            ..Default::default()
        };
        let mut events = runtime(program(&setup, &[0x20ff]), resources, GameWorld::default());
        assert_eq!(events.world.billboards.len(), 1);
        steps(&mut events, 2);
        let particle = &events.world.billboards[&1];
        assert_eq!(particle.position, [2., 0., 10.]);
        assert_eq!(particle.size, [24.; 2]);
        assert_eq!(particle.alpha(events.tick()), 80.);
        steps(&mut events, 3);
        assert!(events.world.billboards.is_empty());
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
        let setup = script(&[
            (
                Call::CreateParticle,
                &[i32::from(kind), 100, 0, 0, 0, 3, 4, 0, 20, 200, -1, 0, 0],
            ),
            (
                Call::CreateEffectObject,
                &[
                    i32::from(kind),
                    100,
                    0,
                    0,
                    0,
                    30,
                    40,
                    0,
                    500,
                    20,
                    200,
                    -1,
                    0,
                    0,
                ],
            ),
        ]);
        let mut events = runtime(
            program(&setup, &[0x20ff]),
            Default::default(),
            Default::default(),
        );
        steps(&mut events, 6);
        let a = &events.world.billboards[&1];
        let b = &events.world.billboards[&2];
        assert_eq!(
            a.recipe,
            if COOKING_CLOUDS.contains(&kind) {
                GLOW_SPRITE
            } else {
                kind
            }
        );
        assert_eq!(a.position, [15., 20., 0.]);
        assert_eq!(a.position, b.position);
        assert_eq!(a.rotation, b.rotation);
        assert_eq!(a.alpha(events.tick()), b.alpha(events.tick()));
        steps(&mut events, 96);
        assert!(events.world.billboards.is_empty());
    }
}

#[test]
fn changing_particle_velocity_preserves_position_until_the_next_motion_update() {
    let setup = script(&[
        (
            Call::CreateParticle,
            &[0, 100, 0, 0, 0, 0, 0, 0, 20, 200, -1, 0, 0],
        ),
        (Call::SetEffectProperty, &[1, 129, 50]),
        (Call::SetEffectProperty, &[1, 131, -150]),
    ]);
    let change = script(&[(Call::SetEffectProperty, &[1, 138, 2])]);
    let mut events = interactive_effect(&setup, &change);
    steps(&mut events, 3);
    assert_eq!(events.world.billboards[&1].position, [1., 0., -3.]);
    assert!(events.trigger(42, true).unwrap());
    events.step().unwrap();
    events.step().unwrap();
    assert_eq!(events.world.billboards[&1].position, [2., 0., -6.]);
    events.step().unwrap();
    assert_eq!(events.world.billboards[&1].position, [4., 0., -7.5]);
}

#[test]
fn directed_particles_retain_direction_while_stopped_and_can_resume_at_fractional_speed() {
    for kind in [0, 27] {
        let setup = script(&[(
            Call::CreateEffectObject,
            &[kind, 100, 0, 0, 0, 10, 0, 0, 99, 20, 255, 0, 0, 0],
        )]);
        let change = script(&[(Call::SetEffectProperty, &[1, 136, 50])]);
        let mut events = interactive_effect(&setup, &change);
        let position = |world: &GameWorld| match kind {
            0 => world.billboards[&1].position,
            _ => world.refractions[&1].position,
        };
        steps(&mut events, 3);
        assert_eq!(position(&events.world), [0.; 3]);
        assert!(events.trigger(42, true).unwrap());
        steps(&mut events, 2);
        assert_eq!(position(&events.world), [0.; 3]);
        events.step().unwrap();
        assert_eq!(position(&events.world), [0.5, 0., 0.]);
    }
}

#[test]
fn explicit_particle_tints_can_replace_palette_channels_with_neutral() {
    for channel in 0..3 {
        let mut world = controlled_world();
        let mut expected = [10, 20, 30, 255];
        world.effect_palette.0[0] = expected;
        let code = script(&[(
            Call::CreateEffectObject,
            &[10, 30, 0, 0, 0, 0, 0, 0, 0, 20, 255, 0, 0, 0],
        )]);
        let change = script(&[(Call::SetEffectProperty, &[1, 125 + channel as i32, 64])]);
        let mut events = runtime(program(&code, &change), ResourceLibrary::default(), world);
        steps(&mut events, 3);
        assert!(events.trigger(42, true).unwrap());
        events.step().unwrap();
        assert_eq!(events.world.billboards[&1].rgba, expected);
        events.step().unwrap();
        expected[channel] = 64;
        assert_eq!(events.world.billboards[&1].rgba, expected);
    }
}

#[test]
fn ripple_tint_and_growth_apply_after_the_current_motion_update() {
    let main = script(&[(
        Call::CreateEffectObject,
        &[27, 40, 0, 0, 0, 1, 0, 0, 100, 100, 255, 0, 0, 0],
    )]);
    let change = script(&[
        (Call::SetEffectProperty, &[1, 135, 200]),
        (Call::SetEffectProperty, &[1, 125, 225]),
        (Call::SetEffectProperty, &[1, 126, 225]),
        (Call::SetEffectProperty, &[1, 127, 100]),
    ]);
    let mut events = interactive_effect(&main, &change);
    steps(&mut events, 10);
    let size = events.world.refractions[&1].size;
    assert!(events.trigger(42, true).unwrap());
    events.step().unwrap();
    assert_eq!(events.world.refractions[&1].size, size);
    assert_eq!(events.world.refractions[&1].tint, [None; 3]);
    events.step().unwrap();
    assert_eq!(events.world.refractions[&1].size, size);
    assert_eq!(events.world.refractions[&1].tint, [225, 225, 100].map(Some));
    events.step().unwrap();
    assert_eq!(events.world.refractions[&1].size, size + 2.);
}

#[test]
fn model_particles_animate_and_expire_without_aliasing_actor_handles() {
    const MODEL: i32 = 9;
    const PERMANENT: i32 = i16::MAX as i32;
    const ANGULAR_Z: i32 = 431;
    const SCALE_X: i32 = 432;
    const VELOCITY_X: i32 = 423;
    let setup = script(&[
        (
            Call::CreateModelParticle,
            &[MODEL, PERMANENT, 0, 0, 0, 0, 0, 0, 100, 255, 0],
        ),
        (Call::SetModelParticleProperty, &[1, ANGULAR_Z, 40]),
        (Call::SetModelParticleProperty, &[1, SCALE_X, 150]),
        (Call::SetModelParticleProperty, &[1, 438, 300]), // Red is a byte.
        (
            Call::CreateModelParticle,
            &[MODEL, 2, 0, 0, 0, 0, 0, 0, 100, 255, -10],
        ),
        (Call::SetModelParticleProperty, &[2, VELOCITY_X, 100]),
        (Call::SetModelParticleProperty, &[2, 448, 2]), // Linear fade.
    ]);
    let mut world = controlled_world();
    world.insert_actor(1, Actor::new(MODEL as u32, [99.; 3]));
    let resources = ResourceLibrary {
        bindings: [(MODEL, (ResourceKind::Model, MODEL as u32))].into(),
        ..Default::default()
    };
    let reverse = script(&[(Call::SetModelParticleProperty, &[1, ANGULAR_Z, -40])]);
    let mut events = runtime(program(&setup, &reverse), resources, world);
    events.step().unwrap();
    assert_eq!(events.world.model_particles[&1].rgba[0], 44);
    assert_eq!(events.world.model_particles[&2].position, [0.; 3]);
    assert_eq!(events.world.model_particles[&2].rgba[3], 255);
    events.step().unwrap();
    assert_eq!(events.world.model_particles[&2].position, [1., 0., 0.]);
    events.step().unwrap();
    assert_eq!(events.world.model_particles[&2].position, [2., 0., 0.]);
    assert_eq!(events.world.model_particles[&2].rgba[3], 255 - 2 * 10);
    events.step().unwrap();
    assert!(!events.world.model_particles.contains_key(&2));
    let permanent = &events.world.model_particles[&1];
    assert!((permanent.rotation[2] - 0.4 * (events.tick() - 1) as f32).abs() < 0.0001);
    assert_eq!(permanent.scale, [1.5, 1., 1.]);
    assert_eq!(events.world.actors[&1].position, [99.; 3]);

    let before = permanent.rotation[2];
    assert!(events.trigger(42, true).unwrap());
    steps(&mut events, 2);
    assert!((events.world.model_particles[&1].rotation[2] - before - 0.8).abs() < 0.0001);
    events.step().unwrap();
    assert!((events.world.model_particles[&1].rotation[2] - before - 0.4).abs() < 0.0001);
}

#[test]
fn controlled_actor_ambient_sound_starts_and_stops_on_the_current_leader() {
    // The movement sound starts and stops on the current party leader.
    let setup = script(&[(
        Call::SetActorAmbientSound,
        &[CONTROLLED_ACTOR, 181, 200, 800],
    )]);
    let clear = script(&[(Call::SetActorAmbientSound, &[CONTROLLED_ACTOR, -1, 0, 0])]);
    let mut world = GameWorld::default();
    world.controlled_actor = 5;
    world.input_enabled = true;
    world.insert_actor(5, Actor::new(5, [0.; 3]));
    let resources = scene_resources();
    let key = resources
        .library
        .as_ref()
        .unwrap()
        .native_key::<resonance_content::sound::Definition>(181)
        .unwrap();
    let mut events = runtime(program(&setup, &clear), resources, world);
    steps(&mut events, 2);
    assert!(matches!(
        events.world.audio_commands.as_slice(),
        [AudioCommand::Named(NamedAudioCommand::Sound {
            sound,
            repeat: true,
            volume: 72,
            slot: Some(5),
            ..
        })] if sound == &key
    ));
    events.world.audio_commands.clear();
    assert!(events.trigger(42, true).unwrap());
    steps(&mut events, 2);
    assert!(events.world.actors[&5].ambient_sound.is_none());
    assert!(matches!(
        events.world.audio_commands.as_slice(),
        [AudioCommand::StopSound(5)]
    ));
}

#[test]
fn actor_sounds_attenuate_pan_and_ignore_removed_emitters() {
    let resources = scene_resources();
    let sound_key = resources
        .library
        .as_ref()
        .unwrap()
        .native_key::<resonance_content::sound::Definition>(154)
        .unwrap();
    let code = script(&[
        (Call::PlayActorSound, &[10, 154, 200, 1000]),
        (Call::PlayActorSound, &[11, 154, 200, 1000]),
        (Call::PlayActorSound, &[12, 154, 100, 1000]),
        (Call::PlayActorSound, &[999, 154, 100, 1000]),
    ]);
    let mut world = GameWorld::default();
    world.controlled_actor = 1;
    for (id, x) in [(1, 0.), (10, -500.), (11, 250.), (12, 2000.)] {
        world.insert_actor(id, Actor::new(1, [x, 0., 0.]));
    }
    let mut camera = camera::CameraRig::default();
    camera.position = [0., -1000., 0.];
    camera.target = [0.; 3];
    world.field_camera = Some(camera);
    let events = runtime(program(&code, &[0x20ff]), resources, world);
    let commands = &events.world.audio_commands;
    assert_eq!(commands.len(), 3);
    assert!(matches!(
        &commands[0],
        AudioCommand::Named(NamedAudioCommand::Sound {
            sound,
            volume: 100,
            pan: 0..64,
            slot: None,
            repeat: false,
        }) if sound == &sound_key
    ));
    assert!(matches!(
        &commands[1],
        AudioCommand::Named(NamedAudioCommand::Sound {
            sound,
            volume: 22,
            pan: 65..=127,
            slot: None,
            repeat: false,
        }) if sound == &sound_key
    ));
    assert!(
        matches!(&commands[2], AudioCommand::Named(NamedAudioCommand::Sound { sound, volume: 0, .. }) if sound == &sound_key)
    );
}

#[test]
fn sewer_actor_sound_sentinel_preserves_the_preceding_cue() {
    let resources = scene_resources();
    let sound_key = resources
        .library
        .as_ref()
        .unwrap()
        .native_key::<resonance_content::sound::Definition>(318)
        .unwrap();
    // SEW_D00's background event plays cue 318, then immediately issues
    // PlayActorSound(actor, -1, 0, 0). Actor audio uses an unbound voice:
    // the sentinel neither starts a sound nor releases the preceding cue.
    for sentinel in [-1, 0xffff] {
        let code = script(&[
            (Call::PlayActorSound, &[10, 318, 127, 2000]),
            (Call::PlayActorSound, &[10, sentinel, 0, 0]),
        ]);
        let mut world = GameWorld::default();
        world.controlled_actor = 1;
        world.insert_actor(1, Actor::new(1, [0.; 3]));
        world.insert_actor(10, Actor::new(1, [0.; 3]));
        let events = runtime(program(&code, &[0x20ff]), resources.clone(), world);
        assert!(matches!(
            events.world.audio_commands.as_slice(),
            [AudioCommand::Named(NamedAudioCommand::Sound {
                sound,
                volume: 127,
                pan: 64,
                slot: None,
                repeat: false,
            })] if sound == &sound_key
        ));
    }
}

#[test]
fn sound_slot_controls_ignore_unknown_operations_and_continue() {
    let resources = scene_resources();
    let sound_key = resources
        .library
        .as_ref()
        .unwrap()
        .native_key::<resonance_content::sound::Definition>(164)
        .unwrap();
    let code = script(&[
        (Call::ConfigureSound, &[1, 255, 102]),
        (Call::ConfigureSound, &[1, 100, 90]),
        (Call::ConfigureSound, &[1, 101, -60]),
        (Call::ConfigureSound, &[1, 102, 255]),
        (Call::ConfigureSound, &[2, -1, 0]),
        (Call::PlaySoundSimple, &[164, 0]),
    ]);
    let events = runtime(program(&code, &[0x20ff]), resources, Default::default());
    assert!(matches!(
        events.world.audio_commands.as_slice(),
        [
            AudioCommand::SoundVolume {
                slot: 1,
                volume: 90
            },
            AudioCommand::SoundPan { slot: 1, pan: 34 },
            AudioCommand::StopSound(1),
            AudioCommand::Named(NamedAudioCommand::Sound { sound, .. }),
        ] if sound == &sound_key
    ));
    assert_eq!(events.active_instances(), 0);
}

#[test]
fn scripted_sound_volume_uses_the_low_seven_bits() {
    // These are authored volumes in Dirk's house, Izoold and Toize Mine.
    let code = script(&[
        (Call::PlaySound, &[390, 0, -80, 255]),
        (Call::PlaySound, &[132, 0, 200, 255]),
        (Call::ConfigureSound, &[1, 100, -80]),
        (Call::ConfigureSound, &[1, 100, 200]),
    ]);
    let resources = scene_resources();
    let keys = [390, 132].map(|id| {
        resources
            .library
            .as_ref()
            .unwrap()
            .native_key::<resonance_content::sound::Definition>(id)
            .unwrap()
    });
    let events = runtime(program(&code, &[0x20ff]), resources, Default::default());
    assert!(matches!(
        events.world.audio_commands.as_slice(),
        [
            AudioCommand::Named(NamedAudioCommand::Sound {
                sound: first, volume: 48, repeat: false, ..
            }),
            AudioCommand::Named(NamedAudioCommand::Sound {
                sound: second, volume: 72, repeat: false, ..
            }),
            AudioCommand::SoundVolume {
                slot: 1,
                volume: 48
            },
            AudioCommand::SoundVolume {
                slot: 1,
                volume: 72
            },
        ] if first == &keys[0] && second == &keys[1]
    ));
}

#[test]
fn scripted_sound_minus_one_releases_only_an_explicit_slot() {
    let resources = scene_resources();
    let sound_key = resources
        .library
        .as_ref()
        .unwrap()
        .native_key::<resonance_content::sound::Definition>(164)
        .unwrap();
    let code = script(&[
        (Call::PlaySound, &[164, 0, 255, 0]),
        (Call::PlaySound, &[-1, 0, 255, 0]),
        (Call::PlaySound, &[-1, 0, 0, 4]),
        (Call::PlaySound, &[-1, 0, 255, 255]),
        (Call::PlaySoundSimple, &[-1, 0]),
    ]);
    let events = runtime(program(&code, &[0x20ff]), resources, Default::default());
    let commands = &events.world.audio_commands;
    assert_eq!(
        commands.len(),
        3,
        "unbound -1 requests are consumed as no-ops"
    );
    assert!(matches!(
        &commands[0],
        AudioCommand::Named(NamedAudioCommand::Sound {
            sound,
            slot: Some(0),
            ..
        }) if sound == &sound_key
    ));
    assert!(matches!(commands[1], AudioCommand::StopSound(0)));
    assert!(matches!(commands[2], AudioCommand::StopSound(4)));
    assert!(events.main_finished());
}

#[test]
#[ignore = "requires locally cooked party definitions; no devices"]
fn field_system_leader_commands_read_and_change_the_party_selection() {
    let session = common::session(&asset_root());
    let mut world = GameWorld::default();
    world.party = Some(party::Party::new(&session, Default::default()).unwrap());
    let library = session.namespace.as_ref().unwrap().clone();
    world.party.as_mut().unwrap().field_leader = Some(library.native_key(3).unwrap());
    world.controlled_actor = 1000;
    for (command, expected, leader) in [(13, 3, 3), (14, 3, 2), (13, 2, 2)] {
        let code = script(&[(Call::FieldSystem, &[command, 2])]);
        let resources = ResourceLibrary {
            library: Some(library.clone()),
            session_data: Some(Arc::new(session.clone())),
            ..Default::default()
        };
        let events = runtime(program(&code, &[0x20ff]), resources, world);
        assert_eq!(
            events.memory().read_value(0x20, Width::S32).unwrap(),
            ResourceLibrary::asset(
                &library
                    .native_key::<resonance_content::characters::Entry>(expected)
                    .unwrap()
            )
        );
        assert_eq!(
            events.world.party.as_ref().unwrap().field_leader,
            Some(library.native_key(leader).unwrap())
        );
        assert_eq!(events.world.controlled_actor, 1000);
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
        let movement = script(&[(Call::MoveActor, &[500, 12, 0, 0, 3])]);
        let mut events = runtime(
            program_record(&setup, &movement, 0, 500),
            enemy_resources(),
            world,
        );
        assert_eq!(
            events.world.actors[&500].collidable,
            spawn != Call::SpawnInteractionActor
        );
        steps(&mut events, 5);
        assert_eq!(events.world.actors[&500].position, [0.; 3]);
        assert_eq!(events.world.actors[&500].movement_speed(), speed as f32);
        assert_eq!(
            events.memory().read(0x20, Width::S32).unwrap(),
            i32::from(behavior as u8)
        );
        assert!(events.interact(500).unwrap());
        steps(&mut events, 5);
        assert_eq!(events.world.actors[&500].position, [12., 0., 0.]);
    }
}

#[test]
fn despawned_models_stop_existing_before_their_final_presentation() {
    let setup = script(&[
        (Call::SpawnActor, &[500, 0, 0, 0, 0, 1, 0, 0]),
        (Call::ActorExists, &[500]),
    ]);
    let remove = script(&[(Call::DespawnActor, &[500]), (Call::ActorExists, &[500])]);
    let mut events = runtime(
        program(&setup, &remove),
        enemy_resources(),
        controlled_world(),
    );
    assert_eq!(events.memory().read(0x20, Width::S32).unwrap(), 1);
    assert!(events.trigger(42, true).unwrap());
    events.step().unwrap();
    assert_eq!(events.memory().read(0x20, Width::S32).unwrap(), 0);
    assert!(events.world.actors.contains_key(&500));
    events.step().unwrap();
    assert!(!events.world.actors.contains_key(&500));
}

#[test]
fn scene_script_keys_address_the_first_instance_and_despawn_every_copy() {
    let create = script(&[
        (Call::CreateSceneActor, &[1010, 10, 20, 30, 0, 24, 0, 0]),
        (Call::CreateSceneActor, &[1010, 40, 50, 60, 0, 24, 0, 0]),
        (Call::SetActorProperty, &[1010, 8, 80]),
    ]);
    let resources = ResourceLibrary {
        locators: [24].into(),
        ..Default::default()
    };
    let events = runtime(program(&create, &[0x20ff]), resources, Default::default());
    assert_eq!(events.world.actors.len(), 2);
    let first = &events.world.actors[&1010];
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
    let remove = script(&[(Call::DespawnActor, &[1010])]);
    let events = runtime(
        program(&remove, &[0x20ff]),
        Default::default(),
        events.world,
    );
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
        runtime(
            program(&code, &[0x20ff]),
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
    let mut world = GameWorld::default();
    world.insert_actor(1, Actor::new(1, [0.; 3]));
    let mut events = command(
        world,
        &[(0, 11), (1, 1), (2, 0), (3, 22), (4, 33), (128, 1)],
    );
    steps(&mut events, 4);
    assert_eq!(offsets(&events), [[1., 0.], [0., 0.], [-0.5, 0.]]);

    let mut events = command(events.world, &[(0, 77), (2, 1)]);
    steps(&mut events, 2);
    assert_eq!(offsets(&events), [[1.5, 0.], [0., 1.], [-0.75, 0.]]);
    let mut events = command(events.world, &[(1, 0)]);
    events.step().unwrap();
    assert_eq!(offsets(&events), [[0., 0.], [0., 1.5], [-0.875, 0.]]);
    assert_eq!(events.world.texture_animation_tick, 7);
    assert_eq!(events.world.texture_animation_effect_tick, 7);

    let mut events = command(events.world, &[(128, 0)]);
    steps(&mut events, 2);
    assert_eq!(offsets(&events), [[0., 0.], [0., 1.5], [-1.125, 0.]]);
    assert_eq!(events.world.texture_animation_tick, 7);
    assert_eq!(events.world.effect_tick, 9);
    assert_eq!(events.world.texture_animation_effect_tick, 7);
    let mut events = command(events.world, &[(1, 1), (128, 1)]);
    events.step().unwrap();
    assert_eq!(offsets(&events), [[0.25, 0.], [0., 2.], [-1.25, 0.]]);
    assert_eq!(events.world.texture_animation_tick, 8);
    assert_eq!(events.world.texture_animation_effect_tick, 10);

    let mut events = command(events.world, &[(129, 0)]);
    assert_eq!(offsets(&events), [[0.; 2]; 3]);
    assert_eq!(events.world.texture_animation_tick, 0);
    assert_eq!(events.world.texture_animation_effect_tick, 10);
    assert_eq!(
        events.world.texture_bindings,
        [(0, 77), (1, 1), (2, 1), (3, 22), (4, 33)].into()
    );
    events.step().unwrap();
    assert_eq!(offsets(&events), [[0.25, 0.], [0., 0.5], [-0.125, 0.]]);
    assert_eq!(events.world.texture_animation_tick, 1);
    assert_eq!(events.world.texture_animation_effect_tick, 11);
}

#[test]
fn invisible_interaction_actors_remain_ring_targets_while_ordinary_locators_do_not() {
    let code = script(&[
        (Call::CreateSceneActor, &[1, 0, 0, 0, 0, 24, 0, 0]),
        (Call::SpawnInteractionActor, &[2, 0, 0, 0, 0, 24, 0, 0]),
        (Call::SpawnActor, &[3, 0, 0, 0, 0, 24, 0, 0]),
        (Call::SpawnActor, &[4, 0, 0, 0, 0, 24, 0, 0]),
        (Call::SetActorProperty, &[4, 48, 0]),
    ]);
    let resources = ResourceLibrary {
        locators: [24].into(),
        ..Default::default()
    };
    let events = runtime(program(&code, &[0x20ff]), resources, Default::default());
    let [ordinary, interaction] = [&events.world.actors[&1], &events.world.actors[&2]];
    assert!(!ordinary.visible && !interaction.visible);
    assert!(!ordinary.projectile_target());
    assert!(interaction.projectile_target());
    assert_eq!(interaction.role, ActorRole::Interaction);
    assert!(events.world.actors[&3].ring_contact_disabled);
    assert!(!events.world.actors[&3].projectile_target());
    assert!(events.world.actors[&4].projectile_target());
}

#[test]
fn mapped_buttons_preserve_edges_and_honor_the_native_pause_override() {
    use input::Button::{Menu, Ring};
    let mut input = input::Input::default();
    let read = |input, player, mode, paused| {
        let mut world = GameWorld::default();
        world.input = input;
        world.mapped_input_disabled = paused;
        let code = script(&[(Call::ReadMappedInput, &[player, mode])]);
        runtime(program(&code, &[0x20ff]), Default::default(), world)
            .memory()
            .read(0x20, Width::S32)
            .unwrap()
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
    let code = script(&[(Call::GetCurrentField, &[])]);
    for map in [96, 219, 3000] {
        let mut world = GameWorld::default();
        let resources = scene_resources();
        let key: resonance_content::field::document::Key =
            resources.library.as_ref().unwrap().native_key(map).unwrap();
        world.current_field = Some(key.clone());
        let events = runtime(program(&code, &[0x20ff]), resources, world);
        assert_eq!(
            events.memory().read_value(0x20, Width::S32).unwrap(),
            ResourceLibrary::asset(&key)
        );
    }
}

#[test]
fn scenery_can_be_paused_in_its_creation_update_and_resumed_later() {
    use animation::slot;
    let resources = ResourceLibrary {
        models: [(7, model([slot::IDLE], 120))].into(),
        bindings: [(7, (ResourceKind::Model, 7))].into(),
        ..Default::default()
    };
    let setup = script(&[
        (Call::CreateSceneActor, &[6010, 0, 0, 0, 0, 7, 0, 0]),
        (Call::SetActorAnimationFlags, &[6010, 2]),
    ]);
    let resume = script(&[(Call::SetActorAnimationFlags, &[6010, 0])]);
    let world = controlled_world();
    let mut events = runtime(program(&setup, &resume), resources, world);
    for _ in 0..300 {
        let animation = events.world.actors[&6010].animation.as_ref().unwrap();
        assert_eq!(animation.sample(events.tick(), 0, 120.), 0.);
        events.step().unwrap();
    }
    assert!(events.trigger(42, true).unwrap());
    steps(&mut events, 20);
    assert!(
        events.world.actors[&6010]
            .animation
            .as_ref()
            .unwrap()
            .sample(events.tick(), 0, 120.)
            > 0.
    );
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
    let code = script(&[
        (Call::AudioCommand, &[10]),
        (Call::AudioCommand, &[-2]),
        (Call::AudioCommand, &[97]),
        (Call::AudioCommand, &[-3]),
        (Call::AudioCommand, &[-1]),
    ]);
    let events = runtime(program(&code, &[0x20ff]), resources, Default::default());
    assert!(matches!(
        events.world.audio_commands.as_slice(),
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
        let code = script(&[
            (Call::ConfigureSession, &[setting, 0]),
            (Call::SetEventBit, &[2000]),
        ]);
        let mut events = party_runtime(&code, &[0x20ff]);
        let request = events.world.screen_request.clone().unwrap();
        assert_eq!(request.target, target);
        assert!(!events.player_has_control());
        let tick = events.tick();
        steps(&mut events, 3);
        assert_eq!(events.tick(), tick);
        assert!(!events.world.event_flags.contains(&2000));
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
    let code = script(&[
        (Call::ConfigureSession, &[18, 0]),
        (Call::SetEventBit, &[2000]),
    ]);
    let data = Arc::new(common::session(&asset_root()));
    let mut world = GameWorld::default();
    world.party = Some(party::Party::new(&data, Default::default()).unwrap());
    let mut memory = symphonia_script_vm::Memory::default();
    memory.write(0x24, Width::S32, 17).unwrap();
    memory.write(0x28, Width::S32, 23).unwrap();
    let mut events = EventRuntime::with_state(
        program(&code, &[0x20ff]),
        Arc::new(ResourceLibrary {
            library: data.namespace.clone(),
            session_data: Some(data),
            ..Default::default()
        }),
        world,
        memory,
    )
    .unwrap();
    let request = events.world.screen_request.clone().unwrap();
    assert_eq!(
        request.target,
        resonance_events::session_screen::Target::Credits
    );
    steps(&mut events, 4);
    assert!(!events.world.event_flags.contains(&2000));
    assert!(matches!(
        events.world.audio_commands.as_slice(),
        [AudioCommand::Music(MusicCommand::Stop)]
    ));
    events
        .world
        .screen_request
        .take()
        .unwrap()
        .operation
        .complete(Some(0))
        .unwrap();
    events.step().unwrap();
    assert!(events.world.event_flags.contains(&2000));
    assert_eq!(events.memory().read(0x20, Width::S32).unwrap(), 0);
    assert_eq!(events.world.audio_commands.len(), 1);
    assert_eq!(events.memory().read(0x24, Width::S32).unwrap(), 17);
    assert_eq!(events.memory().read(0x28, Width::S32).unwrap(), 23);
}

#[test]
fn missing_cooked_destination_is_owned_by_the_scene_loader() {
    let code = script(&[
        (Call::PreloadField, &[340]),
        (Call::ChangeField, &[340, 10, 20, 30, 90]),
    ]);
    let resources = scene_resources();
    let key: resonance_content::field::document::Key =
        resources.library.as_ref().unwrap().native_key(340).unwrap();
    let mut events = runtime(program(&code, &[0x20ff]), resources, GameWorld::default());
    assert_eq!(events.world.preload_field, Some(key.clone()));
    let request = events.world.field_transition.as_ref().unwrap().clone();
    assert_eq!(request.map, key);
    steps(&mut events, 3);
    assert!(request.operation.is_pending());
    assert!(!events.player_has_control());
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
            code = script(&[(Call::ChangeField, &[3000, 257, 999, -888, 6])]);
        }
        let resources = scene_resources();
        let location: resonance_content::overworld::landmarks::Key =
            resources.library.as_ref().unwrap().native_key(257).unwrap();
        let mut memory = symphonia_script_vm::Memory::default();
        if keyed {
            memory
                .write_value(0x100, Width::S32, &ResourceLibrary::asset(&location))
                .unwrap();
        }
        let mut events = EventRuntime::with_state(
            program(&code, &[0x20ff]),
            Arc::new(resources),
            GameWorld::default(),
            memory,
        )
        .unwrap();
        assert!(events.world.field_transition.is_none());
        let request = events.world.world_transition.as_ref().unwrap().clone();
        assert_eq!(
            request.target,
            WorldTarget::Landmark {
                key: location,
                direction: 6
            }
        );
        assert!(request.operation.is_pending());
        assert!(!events.player_has_control());
        steps(&mut events, 3);
        assert!(request.operation.is_pending());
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
    let mut events = runtime(
        program(&[0x20ff], &[0x20ff]),
        scene_resources(),
        controlled_world(),
    );
    let tasks = field_task(source);
    let root = events
        .start_authored(tasks.clone(), "test::main", &[])
        .unwrap();
    events.step().unwrap();
    assert!(events.player_has_control());
    events.step().unwrap();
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
    let child = script(&[(Call::YieldCommand, &[0, 1])]);
    let world = controlled_world();
    let resources = scene_resources();
    let location: resonance_content::overworld::landmarks::Key =
        resources.library.as_ref().unwrap().native_key(42).unwrap();
    let mut events = runtime(program_kind(&[0x20ff], &child, 1), resources, world);
    assert!(events.enter_landmark(&location, 6).unwrap());
    assert!(!events.enter_landmark(&location, 2).unwrap());
    assert_eq!(events.memory().read(0x24, Width::S32).unwrap(), 6);
    assert!(events.enter_landmark(&location, 8).is_err());
    events.step().unwrap();
    events.step().unwrap();
    assert!(events.player_has_control());
    assert!(events.enter_landmark(&location, 2).unwrap());
    assert_eq!(events.memory().read(0x24, Width::S32).unwrap(), 2);
}

#[test]
fn world_entrance_preserves_fog_and_fixed_destination_camera_coordinates() {
    let code = script(&[
        (Call::SelectCamera, &[-1]),
        (
            Call::ConfigureCameraParameters,
            &[43, -2852, 434, -53, -1006, 141, 1, 1],
        ),
        (Call::ConfigureCameraParameters, &[0; 8]),
        (Call::ConfigureCameraFog, &[1, 1000, 14000, 150, 130, 130]),
        (Call::ChangeField, &[29, -360, -424, 11, 0]),
    ]);
    let events = runtime(
        program(&code, &[0x20ff]),
        scene_resources_for([29]),
        GameWorld::default(),
    );
    let camera = &events
        .world
        .field_transition
        .as_ref()
        .unwrap()
        .camera
        .as_ref()
        .unwrap()
        .camera;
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
    let current = events.world.field_camera.as_ref().unwrap().current();
    assert!(current.fog.is_none());
    assert_eq!(current.position_bounds, [[-100000., 100000.]; 3]);
}
fn program(main: &[u16], child: &[u16]) -> Arc<Program> {
    program_kind(main, child, 2)
}
fn program_kind(main: &[u16], child: &[u16], kind: u16) -> Arc<Program> {
    program_record(main, child, kind, 42)
}
fn program_record(main: &[u16], child: &[u16], kind: u16, key: u32) -> Arc<Program> {
    program_with_dialogue(main, child, kind, key, "")
}
fn program_with_dialogue(
    main: &[u16],
    child: &[u16],
    kind: u16,
    key: u32,
    lines: &str,
) -> Arc<Program> {
    let mut words = vec![
        10,
        0,
        0,
        1,
        0,
        kind,
        (key >> 16) as u16,
        key as u16,
        0,
        main.len() as u16,
    ];
    words.extend(main);
    words.extend(child);
    if !lines.is_empty() {
        return Arc::new(resonance_content::test_support::dialogue_program(
            &words, lines,
        ));
    }
    Arc::new(
        Program::decode(
            &words
                .into_iter()
                .flat_map(u16::to_be_bytes)
                .collect::<Vec<_>>(),
        )
        .unwrap(),
    )
}
fn runtime(program: Arc<Program>, resources: ResourceLibrary, world: GameWorld) -> EventRuntime {
    EventRuntime::with_state(program, Arc::new(resources), world, Default::default()).unwrap()
}
fn scene_resources() -> ResourceLibrary {
    scene_resources_for([29, 96, 136, 219, 332, 340, 416, 3000])
}
fn scene_resources_for(ids: impl IntoIterator<Item = u32>) -> ResourceLibrary {
    static SOURCE: std::sync::OnceLock<resonance_content::library::Library> =
        std::sync::OnceLock::new();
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
fn party_runtime(main: &[u16], child: &[u16]) -> EventRuntime {
    let data = Arc::new(common::session(&asset_root()));
    let mut world = GameWorld::default();
    world.party = Some(party::Party::new(&data, Default::default()).unwrap());
    runtime(
        program(main, child),
        ResourceLibrary {
            library: data.namespace.clone(),
            session_data: Some(data),
            ..Default::default()
        },
        world,
    )
}
fn saved_world(events: &EventRuntime) -> (GameWorld, symphonia_script_vm::Memory) {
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
    let mut world = GameWorld::default();
    world.party = Some(party);
    world.controlled_actor = 1;
    world.insert_actor(1, actor);
    world
}

fn modeled_party_resources() -> ResourceLibrary {
    use resonance_content::{field::document, resources::NativeBindings, session::SessionData};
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
    let mut world = controlled_world();
    world.controlled_actor = 2;
    world.current_field =
        Some(resonance_content::field::document::Key::new("fields/scene-95").unwrap());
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
    let resources = ResourceLibrary {
        models: [(1, model([animation::slot::IDLE, animation::slot::TALK], 10))].into(),
        ..Default::default()
    };
    let mut events = runtime(program(&[0x20ff], &[0x20ff]), resources, world);
    events
        .start_authored(field_task(source), "test::main", &[actor.into()])
        .unwrap();
    steps(&mut events, 14);
    assert_eq!(events.world.actors[&1].position, [10., 0., 0.]);
    steps(&mut events, 16);
    assert!(events.player_has_control());
    let clip = events.world.actors[&1].field_model_animation().unwrap();
    assert_eq!(clip.sample(events.world.tick, 0, 10.), 5.);
    assert_eq!(clip.rate, 0.);
}

#[test]
fn wing_profiles_follow_their_models_and_keep_instance_state_isolated() {
    use resonance_content::animation::{Bone, Skeleton, Transform};
    let resource = 10;
    for id in [20, 30] {
        let wings = ModelResource {
            names: vec!["tip".into()],
            attachments: ModelAttachments {
                skeleton: Some(Arc::new(Skeleton {
                    bones: vec![Bone {
                        name: "tip".into(),
                        parent: None,
                        parent_transform: None,
                        shadow_bounds: true,
                        bind: Transform {
                            translation: [100., 0., 0.],
                            ..Default::default()
                        },
                    }],
                })),
                ..Default::default()
            },
            ..Default::default()
        };
        let resources = ResourceLibrary {
            models: [(resource, wings)].into(),
            ..Default::default()
        };
        let mut world = controlled_world();
        let mut wing = Actor::new(resource, [200., 0., 0.]);
        wing.set_wings(WingStyle::Layered);
        world.insert_actor(id, wing);
        let remove_parent = script(&[(Call::DespawnActor, &[2])]);
        let mut events = runtime(program(&[0x20ff], &remove_parent), resources, world);
        steps(&mut events, 4);
        assert_eq!(events.world.billboards.len(), 1);
        let spark = events.world.billboards.values().next().unwrap();
        assert!((285. ..=316.).contains(&spark.position[0]));
        assert!((-15. ..=16.).contains(&spark.position[1]));
        events
            .world
            .actors
            .get_mut(&id)
            .unwrap()
            .appearance
            .model_hidden = true;
        steps(&mut events, 4);
        assert_eq!(events.world.billboards.len(), 1);

        events
            .world
            .insert_actor(2, Actor::new(resource, [1000., 0., 0.]));
        let wing = events.world.actors.get_mut(&id).unwrap();
        wing.appearance.model_hidden = false;
        wing.attachment = Some(resonance_events::Attachment {
            actor: 2,
            bone: "tip".into(),
        });
        events.step().unwrap();
        assert!(events.trigger(42, true).unwrap());
        steps(&mut events, 4);
        let spark = events.world.billboards.values().last().unwrap();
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
    let mut events = runtime(
        program(&[0x20ff], &[0x20ff]),
        ResourceLibrary::default(),
        world,
    );
    steps(&mut events, 8);
    events.world.actors.get_mut(&40).unwrap().position[0] = 400.;
    steps(&mut events, 8);
    let wings = events.world.actors[&40].wings.as_ref().unwrap();
    let echoes = [0, 1].map(|pass| wings.layer(pass, events.tick()).echo.unwrap());
    assert_eq!(echoes.map(|echo| echo.position[0]), [200., 400.]);
    assert_eq!(echoes[0].rgba(events.tick()), [32, 32, 64, 255]);
}

#[test]
fn sparse_attachments_emit_each_tick_with_affine_parents_fractional_rate_and_pose_delay() {
    use resonance_content::animation::{
        Bone, Channel, FRAME_HZ, Interpolation, Motion, NodeTrack, Skeleton, Track, Transform,
    };
    let skeleton = Arc::new(Skeleton {
        bones: [("parent", None), ("attachment", Some(0))]
            .into_iter()
            .map(|(name, parent)| Bone {
                name: name.into(),
                parent,
                parent_transform: None,
                shadow_bounds: true,
                bind: Transform::default(),
            })
            .collect(),
    });
    // These two TRS nodes compose the original sheared parent matrix.
    let affine_node = |rotation, scale| NodeTrack {
        visibility: None,
        bind: Transform::default(),
        translation: Some(Channel {
            interpolation: Interpolation::Step,
            times: vec![0.],
            values: vec![[0.; 3]],
        }),
        rotation: Some(Channel {
            interpolation: Interpolation::Step,
            times: vec![0.],
            values: vec![rotation],
        }),
        scale: Some(Channel {
            interpolation: Interpolation::Step,
            times: vec![0.],
            values: vec![scale],
        }),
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
            Track {
                bone: 1,
                nodes: vec![std::sync::Arc::new(NodeTrack {
                    visibility: None,
                    translation: Some(Channel {
                        interpolation: Interpolation::Linear,
                        times: vec![0., 2. / FRAME_HZ],
                        values: vec![[0., 1., 3.], [8., 1., 3.]],
                    }),
                    ..NodeTrack::new(Transform::default())
                })],
            },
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
        tracks: vec![Track {
            bone: 1,
            nodes: vec![std::sync::Arc::new(NodeTrack {
                visibility: None,
                translation: Some(Channel {
                    interpolation: Interpolation::Linear,
                    times: vec![0.],
                    values: vec![[4., 5., 6.]],
                }),
                ..NodeTrack::new(Transform::default())
            })],
        }],
    };
    model.clips.get_mut(&13).unwrap().attachments =
        Some(AttachmentPose::new(skeleton, Arc::new(layer)).unwrap());
    let resources = ResourceLibrary {
        models: [(1, model)].into(),
        ..Default::default()
    };
    let mut actor = Actor::new(1, [1.9, -1.9, 0.]);
    let mut animation = Animation::new(1, 12, 4, 0);
    animation.rate = 0.5;
    actor.animation = Some(animation);
    actor.scripted_animation = true;
    let mut world = GameWorld::default();
    world.actors.insert(1, actor);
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
    let mut events = runtime(program(&code, &[0x20ff]), resources, world);
    // Startup and catch-up run the VM independently of rendered frames.
    steps(&mut events, 6);
    assert_eq!(
        events
            .world
            .billboards
            .values()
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
    let actor = events.world.actors.get_mut(&1).unwrap();
    actor
        .scenery_animations
        .insert(0, Animation::new(1, 13, 4, 0));
    let point = events
        .resources()
        .attachment_point(&events.world.actors[&1], 1, 2)
        .unwrap();
    // The scenery layer moves the emitter, retaining the base's affine parent.
    for (actual, expected) in point.into_iter().zip([12.4, 3.1, 6.]) {
        assert!((actual - expected).abs() < 0.001);
    }
}

#[test]
fn camera_follows_a_slotless_leader_when_switching_to_a_native_member() {
    let resources = modeled_party_resources();
    let guest = resonance_content::characters::Key::new("characters/guest").unwrap();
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
    code.extend(script(&[
        (Call::YieldCommand, &[0, 1]),
        (Call::SelectPartyMember, &[1]),
    ]));
    let mut events = runtime(program(&code, &[0x20ff]), resources, world);
    let target = |e: &EventRuntime| e.world.field_camera.as_ref().unwrap().current().actor;
    assert_eq!(target(&events), slot);
    events.step().unwrap();
    assert_eq!(events.world.controlled_actor, 1);
    assert_eq!(target(&events), 1);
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
        let code = script(&[(Call::SelectPartyMember, &[selection])]);
        let events = runtime(program(&code, &[0x20ff]), resources, world);
        let actor = &events.world.actors[&1];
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
    let mut events = runtime(program(&[0x20ff], &[0x20ff]), resources, world);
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
        code.extend(script(&[
            (Call::SpawnActor, &[1, 40, 50, 0, 0, 1, 0, 0]),
            (Call::SetCameraTargetActor, &[1]),
            (Call::MoveActor, &[1, 44, 50, 0, 2]),
        ]));
        let mut events = runtime(program(&code, &[0x20ff]), resources, world);
        let scales = |world: &GameWorld| {
            [1, 3].map(|id| {
                world
                    .field_model_actor(id)
                    .unwrap()
                    .field_model_player_scale(world, id)
            })
        };
        events.step().unwrap();
        assert_eq!(events.world.controlled_actor, 3);
        assert_eq!(scales(&events.world), [0.4, 1.]);
        let outgoing = events.world.field_model_actor(1).unwrap();
        assert!(outgoing.field_model_pose().visible());
        events.step().unwrap();
        assert_eq!(scales(&events.world), [1., 0.4]);
        steps(&mut events, 3);
        let lloyd = &events.world.actors[&1];
        assert!(lloyd.visible);
        assert_eq!(lloyd.position, [44., 50., 0.]);
        assert_eq!(
            events
                .world
                .actors
                .values()
                .filter(|a| a.resource == Some(base))
                .count(),
            1,
        );
        assert_eq!(
            events.world.field_camera.as_ref().unwrap().current().actor,
            1
        );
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
    let code = script(&[
        (Call::SetPlayerModel, &[398]),
        (Call::YieldCommand, &[0, 2]),
        (Call::SelectPartyMember, &[CONTROLLED_ACTOR]),
    ]);
    let mut events = runtime(program(&code, &[0x20ff]), resources, world);
    let actor = &events.world.actors[&1];
    assert_eq!(actor.resource, Some(scene));
    assert_eq!(actor.animation.as_ref().unwrap().resource, scene);
    assert_eq!(actor.position, [20., 30., 40.]);
    assert_eq!(actor.heading, 135.);
    assert_eq!(
        actor.autonomy.as_ref().unwrap().behavior,
        resonance_events::Behavior::Player
    );
    steps(&mut events, 3);
    assert_eq!(events.world.controlled_actor, 1);
    assert_eq!(events.world.actors[&1].resource, Some(base));
    assert_eq!(events.world.actors[&1].position, [20., 30., 40.]);
}

#[test]
fn uncovered_exsphere_stays_uncovered_when_lloyd_is_recreated() {
    let mut resources = modeled_party_resources();
    let handle = resources.resolve(1, ResourceKind::Model).unwrap();
    let body = resources.models.get_mut(&handle).unwrap();
    body.names = vec!["body".into(), "obj_nuno01".into(), "accessory".into()];
    body.hidden_nodes.insert(2);
    let world = world_with_player(&resources, handle, [0.; 3]);
    let main = script(&[
        (Call::SelectPartyMember, &[1]),
        (Call::YieldCommand, &[0, 1]),
        (Call::SetEventBit, &[29]),
        (Call::SelectPartyMember, &[1]),
    ]);
    let mut events = runtime(program(&main, &[0x20ff]), resources, world);
    assert_eq!(events.world.actors[&1].appearance.hidden_nodes, [2].into());
    events.step().unwrap();
    assert_eq!(
        events.world.actors[&1].appearance.hidden_nodes,
        [1, 2].into()
    );
}

#[test]
fn recreated_player_keeps_the_default_pose_until_its_idle_handler_runs() {
    use animation::slot;
    let mut resources = modeled_party_resources();
    let handle = resources.resolve(1, ResourceKind::Model).unwrap();
    resources.models.get_mut(&handle).unwrap().clips =
        model([slot::IDLE, slot::EVENT_IDLE], 100).clips;
    let world = world_with_player(&resources, handle, [0.; 3]);
    let code = script(&[(Call::SelectPartyMember, &[1])]);
    let mut events = runtime(program(&code, &[0x20ff]), resources, world);
    assert_eq!(
        events.world.actors[&1].animation.as_ref().unwrap().slot,
        slot::IDLE
    );
    steps(&mut events, 20);
    let actor = &events.world.actors[&1];
    let animation = actor.animation.as_ref().unwrap();
    assert_eq!(animation.slot, slot::EVENT_IDLE);
    assert!(animation.sample(events.tick(), 0, 100.) > 0.);
    assert!(!actor.scripted_animation);
}

#[test]
fn confirmed_polygons_preserve_their_coordinates_and_transition_hints() {
    let code = script(&[
        (
            Call::CreateConfirmedTriangleTrigger,
            &[42, 18, 0, 243, 0, 0, 10, 100, 0, 20, 0, 100, 30, 200],
        ),
        (
            Call::CreateConfirmedAreaTrigger,
            &[
                43, 19, 1, 247, 0, 0, 0, 100, 0, 0, 100, 100, 0, 0, 100, 0, 300,
            ],
        ),
    ]);
    let events = runtime(
        program(&code, &[0x20ff]),
        Default::default(),
        Default::default(),
    );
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
    code.extend(script(&[
        (Call::CreateCircleTrigger, &[6002, 10, 0, 0, 40, 80]),
        (Call::CreateCircleTrigger, &[6003, 20, 0, 0, 40, 80]),
        (Call::RemoveTouchTriggers, &[6001]),
        (Call::CreateCircleTrigger, &[6004, 30, 0, 0, 40, 80]),
    ]));
    let events = runtime(
        program(&code, &[0x20ff]),
        Default::default(),
        Default::default(),
    );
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
    let code = script(&[
        (
            Call::CreateConfirmedLineTrigger,
            &[42, 18, 0, 330, 0, 0, 0, 10, 10, 0, 200],
        ),
        (
            Call::CreateAreaTrigger,
            &[42, 0, 0, 0, 10, 0, 0, 10, 10, 0, 0, 10, 0, 200],
        ),
        (Call::CreateTouchLineTrigger, &[42, 0, 0, 0, 10, 10, 0, 200]),
        (Call::CreateTouchLineTrigger, &[43, 0, 0, 0, 10, 10, 0, 200]),
        (Call::SetTouchTriggerMetadata, &[42, 0x10002, -1, -2]),
        (Call::SetTouchTriggerMetadata, &[43, 0, 1, 337]),
        (Call::SetTouchTriggerMetadata, &[99, 1, 2, 3]),
    ]);
    let events = runtime(
        program(&code, &[0x20ff]),
        Default::default(),
        Default::default(),
    );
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
    let change = script(&[(Call::SpawnActor, &[-101, 0, 0, 0, 6, 1, 0, -1])]);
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
    steps(&mut events, 2);
    assert!(!events.world.emotes.contains_key(&0));
    assert!(events.trigger(42, true).unwrap());
    events.step().unwrap();
    assert_eq!(events.world.emotes[&0].id, -101);
    assert_eq!(events.world.emotes[&4].kind, emote::Kind::LightBulb);
    steps(&mut events, 2);
    assert_eq!(events.world.emotes.len(), 2);
}

#[test]
fn full_emote_pool_ignores_spawns_and_despawn_clears_repeated_ids() {
    let mut setup = Vec::new();
    for _ in 0..200 {
        native(&mut setup, Call::SpawnActor, &[-100, 0, 0, 0, 5, 1, 0, -1]);
    }
    native(&mut setup, Call::SpawnActor, &[-100, 0, 0, 0, 6, 1, 0, -1]);
    setup.push(0x20ff);
    let change = script(&[
        (Call::DespawnActor, &[-100]),
        (Call::SpawnActor, &[-101, 0, 0, 0, 6, 1, 0, -1]),
    ]);
    let mut world = controlled_world();
    world.insert_actor(1, Actor::new(1, [0.; 3]));
    let mut events = runtime(program(&setup, &change), Default::default(), world);
    assert_eq!(events.world.emotes.len(), 200);
    assert!(
        events
            .world
            .emotes
            .values()
            .all(|emote| emote.kind == emote::Kind::Exclamation)
    );
    assert!(events.trigger(42, true).unwrap());
    events.step().unwrap();
    assert_eq!(events.world.emotes.len(), 1);
    assert_eq!(events.world.emotes[&0].id, -101);
}

#[test]
fn emotes_resolve_the_current_party_leader_alias() {
    let code = script(&[(
        Call::SpawnActor,
        &[-100, 0, 0, 0, 10, resonance_events::CONTROLLED_ACTOR, 0, 30],
    )]);
    let mut world = GameWorld::default();
    world.controlled_actor = 7;
    world.insert_actor(7, Actor::new(7, [0.; 3]));
    let mut events = runtime(program(&code, &[0x20ff]), Default::default(), world);
    assert_eq!(events.world.emotes[&0].actor, 7);
    steps(&mut events, 30);
    assert!(events.world.emotes.contains_key(&0));
    events.step().unwrap();
    assert!(!events.world.emotes.contains_key(&0));
}

#[test]
fn wandering_pauses_for_conversation_and_yields_to_scripted_motion() {
    use animation::slot;
    let setup = script(&[(Call::SpawnActor, &[42, 100, 200, 0, 0, 5, 2, 3])]);
    let resources = ResourceLibrary {
        bindings: [(5, (ResourceKind::Model, 5))].into(),
        models: [(5, model([slot::IDLE, slot::WALK], 100))].into(),
        ..Default::default()
    };
    let mut world = controlled_world();
    world.field_camera = Some(Default::default());
    let conversation = script(&[(Call::YieldCommand, &[0, 60])]);
    let mut events = runtime(program_kind(&setup, &conversation, 0), resources, world);
    for _ in 0..360 {
        events.step().unwrap();
        if events.world.actors[&42].position != [100., 200., 0.] {
            break;
        }
    }
    let position = events.world.actors[&42].position;
    assert_ne!(position, [100., 200., 0.]);
    events.world.input_enabled = false;
    steps(&mut events, 20);
    assert_eq!(events.world.actors[&42].position, position);
    events.world.input_enabled = true;
    assert!(events.interact(42).unwrap());
    events
        .world
        .actors
        .get_mut(&42)
        .unwrap()
        .autonomy
        .as_mut()
        .unwrap()
        .begin_conversation();
    steps(&mut events, 30);
    assert_eq!(events.world.actors[&42].position, position);
    // Scripted destinations remain usable while the conversation owns input.
    let destination = [position[0] + 100., position[1], position[2]];
    events.world.actors.get_mut(&42).unwrap().motion = Some(ActorMotion {
        target: destination,
        speed: 20.,
    });
    steps(&mut events, 6);
    assert_eq!(events.world.actors[&42].position, destination);
    for _ in 0..360 {
        events.step().unwrap();
        if events.player_has_control() && events.world.actors[&42].position != destination {
            break;
        }
    }
    assert!(events.player_has_control());
    assert_ne!(events.world.actors[&42].position, destination);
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
        let mut world = GameWorld::default();
        world.current_field =
            Some(resonance_content::field::document::Key::new("fields/scene-95").unwrap());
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
        let mut events = runtime(program(&setup, &[0x20ff]), resources, world);
        let mut seed = events.world.random_state;
        let mut last_frame = 0;
        for (tick, progress) in [999, 1000, 1999, 2000, 2000].into_iter().enumerate() {
            events.step().unwrap();
            assert_eq!(
                events.memory().read(ANGEL_PROGRESS, Width::S32).unwrap(),
                progress
            );
            let colette = &events.world.actors[&2002];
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
            assert_eq!(events.eye_frame(lloyd).unwrap(), 4);
            assert_eq!(lloyd.appearance.hidden_nodes.contains(&0), tick >= 2);
            assert_eq!(
                events.world.actors[&2001]
                    .appearance
                    .hidden_nodes
                    .contains(&0),
                tick >= 1
            );
        }
    }
}

#[test]
fn scripted_eye_modes_enable_blinking_or_a_fixed_expression() {
    let mut world = GameWorld::default();
    world.controlled_actor = 1;
    world.actors.insert(1, Actor::new(1, [0.; 3]));
    for mode in [1, 0, 6, 1, 1] {
        let code = script(&[(Call::SetActorFace, &[999_999, mode])]);
        let mut events = runtime(program(&code, &[0x20ff]), blinking_models(&[1]), world);
        assert!(events.world.actors[&1].appearance.eyes.is_none());
        let mut frames = Vec::new();
        for _ in 0..10 {
            events.step().unwrap();
            let face = &events.world.actors[&1].appearance;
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
    let mut world = GameWorld::default();
    world.current_field =
        Some(resonance_content::field::document::Key::new("fields/scene-95").unwrap());
    let seed = world.random_state;
    let mut resources = ResourceLibrary {
        bindings: [(5, (ResourceKind::Model, 5))].into(),
        ..blinking_models(&[5])
    };
    resources.models.get_mut(&5).unwrap().clips = model([12, 24], 30).clips;
    let code = script(&[
        (Call::YieldCommand, &[0, 1]),
        (Call::SpawnActor, &[5, 0, 0, 0, 0, 5, 0, 0]),
        (Call::ConfigureActorAnimation, &[5, -1, 12, 0, 2]),
        (Call::SetActorFace, &[5, 13]),
        (Call::SetActorMouth, &[5, 8]),
        (Call::YieldCommand, &[0, 1]),
        (Call::SetActorPosition, &[5, 80, 20, 0]),
        (Call::SetActorProperty, &[5, 1, 100]),
        (Call::SetActorProperty, &[5, 12, 1]),
        (Call::SetActorProperty, &[5, 8, 95]),
        (Call::SetActorProperty, &[5, 47, 14]),
        (Call::SetActorProperty, &[5, 51, 64]),
        (Call::SetActorProperty, &[5, 16, 3]),
        (Call::SetActorProperty, &[5, 68, 1]),
        (Call::ConfigureActorAnimation, &[5, -1, 24, 0, 2]),
        (Call::SetActorFace, &[5, 8]),
        (Call::SetActorMouth, &[5, 0]),
        (Call::YieldCommand, &[0, 1]),
        (Call::SetActorFace, &[5, 1]),
    ]);
    let mut events = runtime(program(&code, &[0x20ff]), resources, world);
    events.step().unwrap();
    assert_eq!(
        events.world.random_state, seed,
        "fixed eyes started a blink on spawn"
    );
    events.step().unwrap();
    let sheena = &events.world.actors[&5];
    let pose = sheena.field_model_pose();
    assert_eq!((sheena.radius, pose.shadow_radius), (14., 42.));
    assert_eq!(sheena.position, [100., 20., 0.]);
    assert_eq!(pose.position, [0.; 3]);
    assert!(pose.visible());
    assert_eq!((pose.opacity, pose.texture_variant), (255, 0));
    assert_eq!(pose.texture_variant_offset(2), 0.);
    assert_eq!(sheena.field_model_animation().unwrap().slot, 12);
    assert_eq!(events.eye_frame(sheena).unwrap(), 11);
    assert!(matches!(pose.mouth, Some(Face::Frame(6))));
    events.step().unwrap();
    let sheena = &events.world.actors[&5];
    let pose = sheena.field_model_pose();
    assert_eq!(pose.shadow_radius, 14.);
    assert_eq!(pose.position, sheena.position);
    assert!(!pose.visible());
    assert_eq!(
        (pose.opacity, pose.texture_variant, pose.shadow_alpha),
        (95, 3, 64)
    );
    assert_eq!(pose.texture_variant_offset(2), 0.75);
    assert_eq!(sheena.field_model_animation().unwrap().slot, 24);
    assert_eq!(events.eye_frame(sheena).unwrap(), 6);
    assert!(matches!(pose.mouth, Some(Face::Disabled)));
    assert!(
        sheena.appearance.eyes.is_some(),
        "blink starts on its script tick"
    );
}

#[test]
fn capture_isolation_preserves_the_field_poses_held_during_a_movie() {
    let mut world = GameWorld::default();
    world.current_field =
        Some(resonance_content::field::document::Key::new("fields/scene-95").unwrap());
    for id in [1, 2] {
        world.insert_actor(id, Actor::new(1, [0.; 3]));
    }
    let resources = ResourceLibrary {
        models: [(
            1,
            ModelResource {
                names: vec!["node".into()],
                ..Default::default()
            },
        )]
        .into(),
        ..scene_resources()
    };
    let main = script(&[
        (Call::YieldCommand, &[0, 1]),
        (Call::SetActorProperty, &[1, 1, 30]),
        (Call::SetActorProperty, &[2, 1, 30]),
        // Hiding a node retains actor 2's model for the pending presentation.
        (Call::SetActorNodeVisibility, &[2, 0, 0]),
        (Call::SetActorProperty, &[1, 8, 0]),
        (Call::PlayMovieBlocking, &[8]),
    ]);
    let mut events = runtime(program(&main, &[0x20ff]), resources, world);
    events.step().unwrap();
    let tick = events.tick();
    for visible in [&[][..], &[1, 2]] {
        events.world.isolate_field_models(visible);
        events.step().unwrap();
        assert_eq!(events.tick(), tick);
        for id in [1, 2] {
            let actor = events.world.field_model_actor(id).unwrap();
            let sample = actor.field_model_pose();
            assert_eq!(sample.position, [0.; 3]);
            assert_eq!(sample.visible(), visible.contains(&id));
            assert!(!sample.casts_shadow);
            assert_eq!(events.world.actors[&id].position[0], 30.);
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
    let code = script(&[
        (Call::SetCameraTargetActor, &[20]),
        (Call::SetCameraTargetActor, &[999_999]),
        (Call::ResetCameraBounds, &[]),
    ]);
    let events = runtime(program(&code, &[0x20ff]), Default::default(), world);
    assert_eq!(
        events.world.field_camera.as_ref().unwrap().current().actor,
        1
    );
    let camera = events.world.field_camera.as_ref().unwrap().current();
    assert_eq!(camera.position_bounds, [[-100000., 100000.]; 3]);
    assert_eq!(camera.target_bounds, camera.position_bounds);
}

#[test]
fn location_caption_expires_without_retaining_an_unrenderable_actor() {
    let mut code = Vec::new();
    let id = 999_989;
    native(
        &mut code,
        Call::CreateOverlay,
        &[
            id, -1179647, 320, 240, -1, -1, 0, 255, 255, 255, 255, 1, 190,
        ],
    );
    code.push(0x20ff);
    let mut resources = ResourceLibrary::default();
    resources
        .bindings
        .insert(-1179647, (ResourceKind::Overlay, 77));
    let mut events = runtime(program(&code, &[0x20ff]), resources, Default::default());
    for tick in 1..254 {
        events.step().unwrap();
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
    events.step().unwrap();
    assert!(events.world.overlays.is_empty());
    assert!(!events.world.actors.contains_key(&id));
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
        let child = script(&[(Call::SetEventBit, &[42])]);
        let mut events = runtime(
            program_kind(&main, &child, 1),
            Default::default(),
            controlled_world(),
        );
        assert_eq!(events.memory().read(0x100, Width::S32).unwrap(), 0);
        assert!(events.world.event_flags.contains(&7));
        assert!(!events.world.event_flags.contains(&42));
        assert_eq!(events.active_instances(), 0);
        assert!(events.trigger(42, false).unwrap());
        events.step().unwrap();
        assert!(events.world.event_flags.contains(&42));
    }
}

#[test]
fn free_control_allows_the_field_supervisor_and_ambient_scripts() {
    let main = script(&[(Call::SpawnEvent, &[42]), (Call::YieldCommand, &[0, 3])]);
    let child = script(&[(Call::YieldCommand, &[0, 10])]);
    let world = controlled_world();
    let mut events = runtime(program(&main, &child), Default::default(), world);
    assert!(events.player_has_control());
    steps(&mut events, 4);
    assert_eq!(events.active_instances(), 1);
    assert!(events.player_has_control());
    events.world.input_enabled = false;
    assert!(!events.player_has_control());
}

#[test]
fn background_initialization_runs_before_player_control_is_released() {
    let main = script(&[(Call::SpawnEvent, &[42]), (Call::ControlEvent, &[2, 51])]);
    let child = script(&[(Call::SetEventBit, &[42])]);
    let mut events = runtime(
        program(&main, &child),
        Default::default(),
        Default::default(),
    );
    assert!(!events.world.input_enabled);
    events.step().unwrap();
    assert!(events.world.event_flags.contains(&42));
}

#[test]
fn background_event_controls_suspend_its_wait_without_stopping_the_foreground() {
    for (pause, resume) in [(1, 0), (51, 50)] {
        let main = script(&[
            (Call::SpawnEvent, &[42]),
            (Call::YieldCommand, &[0, 1]),
            (Call::ControlEvent, &[2, pause]),
            (Call::YieldCommand, &[0, 3]),
            (Call::ControlEvent, &[2, resume]),
        ]);
        let child = script(&[(Call::YieldCommand, &[0, 4]), (Call::SetEventBit, &[42])]);
        let mut world = GameWorld::default();
        world.mapped_input_disabled = true;
        let mut events = runtime(program(&main, &child), Default::default(), world);
        for _ in 1..7 {
            events.step().unwrap();
            assert!(!events.world.event_flags.contains(&42));
        }
        events.step().unwrap();
        assert!(events.world.event_flags.contains(&42));
        assert_eq!(events.active_instances(), 0);
    }
}

#[test]
fn line_events_use_their_registry_and_finish_once() {
    for confirmed in [false, true] {
        let child = script(&[
            (Call::DisableMappedInput, &[]),
            (Call::YieldCommand, &[0, 3]),
            (Call::EnableMappedInput, &[]),
        ]);
        let mut world = GameWorld::default();
        world.input_enabled = true;
        let mut events = runtime(
            program_kind(&[0x20ff], &child, if confirmed { 2 } else { 1 }),
            Default::default(),
            world,
        );
        assert!(!events.trigger(42, !confirmed).unwrap());
        assert!(events.trigger(42, confirmed).unwrap());
        assert!(!events.trigger(42, confirmed).unwrap());
        assert!(events.world.input_enabled);
        assert!(!events.player_has_control());
        events.step().unwrap();
        assert!(!events.world.input_enabled);
        steps(&mut events, 4);
        assert!(events.world.input_enabled);
        assert_eq!(events.active_instances(), 0);
        assert!(events.player_has_control());
    }
}
#[test]
fn a_guarded_line_event_does_not_take_control_or_restart_walking() {
    let mut world = GameWorld::default();
    world.controlled_actor = 1;
    world.input_enabled = true;
    let mut actor = Actor::new(1, [0.; 3]);
    actor.motion = Some(ActorMotion {
        target: [100., 0., 0.],
        speed: 4.,
    });
    world.actors.insert(1, actor);
    let mut events = runtime(
        program_kind(&[0x20ff], &[0x20ff], 1),
        Default::default(),
        world,
    );
    assert!(events.trigger(42, false).unwrap());
    assert!(events.world.input_enabled);
    assert!(events.world.actors[&1].motion.is_some());
    events.step().unwrap();
    assert_eq!(events.world.actors[&1].position, [4., 0., 0.]);
    assert!(events.world.input_enabled);
    assert_eq!(events.active_instances(), 0);
}

#[test]
fn locomotion_changes_gait_and_preserves_phase_when_speed_changes() {
    let mut resources = ResourceLibrary::default();
    resources.models.insert(1, model([12, 36, 40, 120], 80));
    let mut world = GameWorld::default();
    world.controlled_actor = 1;
    world.input_enabled = true;
    let mut actor = Actor::new(1, [0.; 3]);
    actor.motion = Some(ActorMotion {
        target: [10000., 0., 0.],
        speed: 4.,
    });
    world.actors.insert(1, actor);
    let mut events = runtime(program(&[0x20ff], &[0x20ff]), resources, world);
    steps(&mut events, 10);
    let walk = events.world.actors[&1].animation.as_ref().unwrap();
    assert_eq!(walk.slot, animation::slot::WALK);
    assert!(walk.sample(events.tick(), 0, 80.) > 0.);
    let tick = events.tick();
    let previous = events.world.actors[&1]
        .animation
        .as_ref()
        .unwrap()
        .sample(tick + 1, 0, 80.);
    events
        .world
        .actors
        .get_mut(&1)
        .unwrap()
        .motion
        .as_mut()
        .unwrap()
        .speed = 2.;
    events.step().unwrap();
    let a = events.world.actors[&1].animation.as_ref().unwrap();
    assert_eq!(a.start_tick, 1);
    assert_eq!(a.rate, 1.2);
    assert_eq!(a.sample(events.tick(), 0, 80.), previous);
    events
        .world
        .actors
        .get_mut(&1)
        .unwrap()
        .motion
        .as_mut()
        .unwrap()
        .speed = 8.;
    events.step().unwrap();
    let a = events.world.actors[&1].animation.as_ref().unwrap();
    assert_eq!((a.slot, a.rate, a.blend_ticks), (40, 8. / 7.75, 2));
    events.world.input_enabled = false;
    events
        .world
        .actors
        .get_mut(&1)
        .unwrap()
        .motion
        .as_mut()
        .unwrap()
        .speed = 6.;
    let mut npc = Actor::new(1, [0.; 3]);
    npc.motion = events.world.actors[&1].motion.clone();
    events.world.actors.insert(2, npc);
    events.step().unwrap();
    for (id, slot) in [(1, 120), (2, 36)] {
        let a = events.world.actors[&id].animation.as_ref().unwrap();
        assert_eq!((a.slot, a.rate, a.blend_ticks), (slot, 1., 8));
    }
    let actor = events.world.actors.get_mut(&1).unwrap();
    actor.motion.as_mut().unwrap().target = actor.position;
    events.step().unwrap();
    let actor = &events.world.actors[&1];
    assert!(actor.motion.is_none());
    assert_eq!(actor.animation.as_ref().unwrap().slot, 120);
    events.step().unwrap();
    assert_eq!(events.world.actors[&1].animation.as_ref().unwrap().slot, 12);
}

#[test]
fn rotation_lock_retains_the_displayed_pose_while_script_angles_change() {
    let mut actor = Actor::new(1, [0.; 3]);
    actor.tilt = [12, -8];
    let mut world = GameWorld::default();
    world.actors.insert(1, actor);
    let code = script(&[
        (Call::SetActorProperty, &[1, 35, 20]),
        (Call::SetActorOrientation, &[1, 2, 180]),
        (Call::SetActorProperty, &[1, 7, 1]),
        (Call::SetActorProperty, &[1, 35, 60]),
        (Call::SetActorProperty, &[1, 36, -30]),
        (Call::GetActorProperty, &[1, 35]),
        (Call::YieldCommand, &[0, 1]),
        (Call::MoveActorRelative, &[1, 0, -8, 4, 1]),
        (Call::MoveActorRelative, &[1, 0, -4, 4, 0]),
        (Call::YieldCommand, &[0, 1]),
        (Call::SetActorProperty, &[1, 7, 0]),
    ]);
    let mut events = runtime(program(&code, &[0x20ff]), Default::default(), world);
    assert_eq!(events.memory().read(0x20, Width::S32).unwrap(), 60);
    for _ in 0..2 {
        assert_eq!(events.world.actors[&1].model_heading(), 0.);
        assert_eq!(events.world.actors[&1].tilt_degrees(), [12., -8.]);
        events.step().unwrap();
    }
    assert_eq!(events.world.actors[&1].heading_lock, 0);
    assert_eq!(events.world.actors[&1].model_heading(), 0.);
    assert_eq!(events.world.actors[&1].tilt_degrees(), [12., -8.]);
    events.step().unwrap();
    assert_eq!(events.world.actors[&1].model_heading(), 180.);
    assert_eq!(events.world.actors[&1].tilt_degrees(), [60., -30.]);
}

#[test]
fn backwards_movement_keeps_the_pose_until_arrival_then_allows_turns() {
    for (grounded, scene_locked) in [(true, false), (true, true), (false, false), (false, true)] {
        let mut actor = Actor::new(1, [0.; 3]);
        actor.face(90.);
        actor.grounded = grounded;
        let mut world = GameWorld::default();
        world.actors.insert(1, actor);
        let code = script(&[
            (Call::SetActorOrientation, &[1, 2, 180]),
            (Call::MoveActorRelative, &[1, 0, 20, 4, 1]),
            (Call::YieldCommand, &[0, 1]),
            (Call::SetActorProperty, &[1, 7, 1]),
            (Call::SetActorProperty, &[1, 7, i32::from(scene_locked)]),
            (Call::SetActorProperty, &[1, 35, 40]),
            (Call::MoveActorRelative, &[1, 0, 0, 0, 0]),
            (Call::MoveActor, &[1, 0, -8, 0, 4]),
            (Call::YieldCommand, &[4, 1]),
            (Call::SetActorHeading, &[1, 120]),
            (Call::YieldCommand, &[0, 10]),
            (Call::SetActorProperty, &[1, 7, 0]),
        ]);
        let mut events = runtime(program(&code, &[0x20ff]), Default::default(), world);
        for _ in 0..3 {
            let actor = &events.world.actors[&1];
            assert_eq!(actor.model_heading(), 90.);
            assert_eq!(actor.tilt_degrees(), [0., 0.]);
            events.step().unwrap();
        }
        let actor = &events.world.actors[&1];
        assert!(actor.motion.is_none());
        assert_eq!(actor.position, [0., -8., 0.]);
        assert_eq!(actor.heading, 90.);
        assert_eq!(actor.tilt, [if grounded { 40 } else { 0 }, 0]);
        assert_eq!(
            actor.tilt_degrees(),
            [if grounded && !scene_locked { 40. } else { 0. }, 0.]
        );
        steps(&mut events, 8);
        assert_eq!(
            events.world.actors[&1].model_heading(),
            if scene_locked { 90. } else { 120. }
        );
        steps(&mut events, 8);
        let actor = &events.world.actors[&1];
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
            let mut world = GameWorld::default();
            world.actors.insert(1, actor);
            let code = script(&[
                (turn.0, &turn.1),
                offset,
                (Call::ReadResultRegister, &[1]),
                (Call::YieldCommand, &[0, 1]),
                offset,
                (Call::ReadResultRegister, &[1]),
            ]);
            let mut events = runtime(program(&code, &[0x20ff]), Default::default(), world);
            let actor = &events.world.actors[&1];
            assert_eq!((actor.heading, actor.model_heading()), (90., 270.));
            assert_eq!(events.memory().read(0x20, Width::S32).unwrap(), 271);
            steps(&mut events, 2);
            assert_eq!(events.world.actors[&1].model_heading(), 90.);
            assert_eq!(events.memory().read(0x20, Width::S32).unwrap(), 129);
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
    let mut world = GameWorld::default();
    world.actors.insert(4, actor);
    let mut events = runtime(program(&[0x20ff], &[0x20ff]), Default::default(), world);
    steps(&mut events, 10);
    let actor = &events.world.actors[&4];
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
        let actor = events.world.actors.get_mut(&4).unwrap();
        actor.motion = None;
        actor.face(start);
        actor.target_heading = requested;
        events.step().unwrap();
        let actor = &events.world.actors[&4];
        assert_eq!((actor.heading, actor.target_heading), (heading, target));
    }
}

#[test]
fn dialogue_waits_for_the_speaker_to_turn_and_releases_them_after_dismissal() {
    let code = script(&[
        (Call::ConfigureDialogue, &[1, 64, -1, 1, 0, 0, 0, 0]),
        (Call::MoveActor, &[2, 20, 0, 0, 1]),
        // A fixed screen window can name a speaker without taking over their movement.
        (Call::ConfigureDialogue, &[2, 64, -10, 2, 0, 0, 0, 0]),
        (Call::ConfigureActorAnimation, &[2, -1, 12, 0, 1]),
        (Call::SetActorHeading, &[2, 351]),
        (Call::ConfigureDialogue, &[0, 64, -1, 2, 0, 0, 0, 0]),
        (Call::YieldCommand, &[3, 8]),
        (Call::SetEventBit, &[123]),
        (Call::YieldCommand, &[2, 20]),
        (Call::SetActorHeading, &[2, 180]),
    ]);
    let mut actor = Actor::new(2, [0.; 3]);
    actor.face(180.);
    actor.autonomy = Some(Autonomy::new(Behavior::Wander, 1., actor.position));
    let mut world = GameWorld::default();
    world.actors.insert(2, actor);
    let mut lloyd = Actor::new(1, [0.; 3]);
    lloyd.face(180.);
    world.actors.insert(1, lloyd);
    let resources = ResourceLibrary {
        models: [(2, model([12], 20))].into(),
        ..Default::default()
    };
    let program = program_with_dialogue(&code, &[0x20ff], 2, 42, r#"empty = j"\0";"#);
    let mut events = runtime(program, resources, world);
    assert_eq!(events.world.actors[&2].position, [1., 0., 0.]);
    assert!(events.world.actors[&2].motion.is_none());
    // An already-facing speaker needs no extra update before its window can open.
    assert_eq!(events.world.dialogue[&1].opening_actor, None);
    assert_eq!(events.world.dialogue[&0].opening_actor, Some(2));
    events.step().unwrap();
    assert!(!events.world.event_flags.contains(&123));
    for _ in 0..120 {
        events.step().unwrap();
        if events.world.dialogue[&0].opening_actor.is_none() {
            break;
        }
    }
    assert!(events.world.actors[&2].autonomy.unwrap().conversing);
    assert_eq!(events.world.actors[&2].position, [1., 0., 0.]);
    assert_eq!(events.world.actors[&2].heading, 351.);
    assert_eq!(events.world.dialogue[&0].opening_actor, None);
    events.world.dialogue[&0].operation.advance(1).unwrap();
    steps(&mut events, 2);
    assert!(events.world.event_flags.contains(&123));
    assert_eq!(events.world.actors[&2].target_heading, 351.);
    events.world.dialogue[&0].operation.complete(None).unwrap();
    for _ in 0..120 {
        events.step().unwrap();
        if events.world.actors[&2].heading == 180. {
            break;
        }
    }
    assert_eq!(events.world.actors[&2].heading, 180.);
    assert!(!events.world.actors[&2].autonomy.unwrap().conversing);
}
#[test]
fn event_control_selects_the_leaders_idle_without_overriding_other_actors() {
    for has_event_idle in [false, true] {
        let mut resources = ResourceLibrary::default();
        resources.models.insert(
            3,
            model(
                [12, 60].into_iter().chain(has_event_idle.then_some(116)),
                60,
            ),
        );
        let mut world = GameWorld::default();
        world.controlled_actor = 3;
        world.input_enabled = true;
        world.actors.insert(3, Actor::new(3, [0.; 3]));
        let mut bystander = Actor::new(3, [20., 0., 0.]);
        bystander.idle_animation = 60;
        world.actors.insert(42, bystander);
        let mut events = runtime(program(&[0x20ff], &[0x20ff]), resources, world);
        events.step().unwrap();
        assert_eq!(events.world.actors[&3].animation.as_ref().unwrap().slot, 12);
        events.world.input_enabled = false;
        events.step().unwrap();
        assert_eq!(
            events.world.actors[&3].animation.as_ref().unwrap().slot,
            if has_event_idle { 116 } else { 12 }
        );
        assert_eq!(
            events.world.actors[&42].animation.as_ref().unwrap().slot,
            60
        );
        // Authored event animation always wins over automatic idle selection.
        let actor = events.world.actors.get_mut(&3).unwrap();
        actor.scripted_animation = true;
        actor.animation.as_mut().unwrap().slot = 60;
        events.step().unwrap();
        assert_eq!(events.world.actors[&3].animation.as_ref().unwrap().slot, 60);
        events.world.actors.get_mut(&3).unwrap().scripted_animation = false;
        events.world.input_enabled = true;
        events.step().unwrap();
        assert_eq!(events.world.actors[&3].animation.as_ref().unwrap().slot, 12);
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
    let code = script(&[
        (Call::ResolveScriptResource, &[8]),
        (Call::ConfigureActorAnimation, &[80, 8, 12, 0, 8]),
        (
            Call::ConfigureActorAnimation,
            &[81, 0xffff0000_u32 as i32, 12, 0, 8],
        ),
    ]);
    let mut world = GameWorld::default();
    for id in [80, 81] {
        world.actors.insert(id, Actor::new(8, [0.; 3]));
    }
    let events = runtime(program(&code, &[0x20ff]), resources, world);
    for (id, source, duration) in [
        (80, AnimationSource::Model, 20),
        (81, AnimationSource::Resource, 60),
    ] {
        let animation = events.world.actors[&id].animation.as_ref().unwrap();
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
        let setup = script(&[
            (Call::SpawnActor, &[id, 10, 20, 30, 0, 1, 0, 0]),
            (Call::SpawnActor, &[id, 40, 50, 60, 0, 2, 0, 0]),
            (Call::SetActorPosition, &[id, 100, 200, 300]),
        ]);
        let replace = script(&[
            (Call::DespawnActor, &[id]),
            (Call::SpawnActor, &[id, 70, 80, 90, 0, 2, 0, 0]),
            (Call::SetActorPosition, &[id, 400, 500, 600]),
        ]);
        let mut events = runtime(program(&setup, &replace), resources, controlled_world());
        let first = &events.world.actors[&id];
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
        assert_eq!(
            events.world.scene_actor_ids(id).collect::<Vec<_>>(),
            [id, key]
        );
        assert_eq!(duplicate.resource, Some(2));
        assert_eq!(duplicate.position, [40., 50., 60.]);
        assert_ne!(instance, duplicate.instance);
        assert_eq!(events.world.actors.len(), 2);
        assert!(events.trigger(42, true).unwrap());
        steps(&mut events, 2);
        assert_eq!(events.world.actors.len(), 1);
        assert_eq!(events.world.scene_actor_ids(id).collect::<Vec<_>>(), [id]);
        let replacement = &events.world.actors[&id];
        assert_eq!(replacement.resource, Some(2));
        assert_eq!(replacement.position, [400., 500., 600.]);
        assert_ne!(replacement.instance, instance);
    }
}

#[test]
fn zero_id_spawns_keep_independent_models_but_cannot_be_addressed() {
    let resources = ResourceLibrary {
        bindings: [(1, (ResourceKind::Model, 1))].into(),
        models: [(1, model([12], 20))].into(),
        ..Default::default()
    };
    let code = script(&[
        (Call::SpawnActor, &[0, 10, 20, 30, 0, 0, 0, 0]),
        (Call::SpawnActor, &[0, 40, 50, 60, 0, 0, 0, 0]),
        (Call::SetActorPosition, &[0, 100, 200, 300]),
        (Call::DespawnActor, &[0]),
    ]);
    let events = runtime(program(&code, &[0x20ff]), resources, GameWorld::default());
    assert!(!events.world.actors.contains_key(&0));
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
        let code = script(&[
            (Call::ResolveScriptResource, &[resource as i32]),
            (Call::SpawnActor, &[80, 0, 0, 0, 0, handle, 0, 0]),
        ]);
        let error = match EventRuntime::new(program(&code, &[0x20ff]), Arc::new(resources)) {
            Ok(_) => panic!("geometry instantiated without its caller's palette"),
            Err(error) => error,
        };
        assert!(format!("{error:#}").contains("requires caller-supplied textures"));
    }
}

#[test]
fn animation_commands_ignore_removed_actors_before_resolving_their_resources() {
    let code = script(&[(Call::ConfigureActorAnimation, &[714, 12345, 80, 1, 8])]);
    let events = runtime(
        program(&code, &[0x20ff]),
        Default::default(),
        Default::default(),
    );
    assert!(events.world.actors.is_empty());
}

#[test]
fn field_animation_commands_step_scripted_movement_and_select_the_last_clip() {
    let setup = script(&[
        (Call::YieldCommand, &[0, 1]),
        (Call::MoveActor, &[2, 100, 0, 0, 4]),
        (Call::ConfigureActorAnimation, &[2, -1, 12, 0, 8]),
        (Call::ConfigureActorAnimation, &[2, 0, 0, 0, 0]),
        (Call::ConfigureActorAnimation, &[2, -1, 24, 0, 8]),
        (Call::GetActorProperty, &[2, 1]),
        (Call::YieldCommand, &[0, 2]),
    ]);
    let mut resources = ResourceLibrary::default();
    resources.models.insert(2, model([12, 24], 32));
    let mut world = GameWorld::default();
    world.insert_actor(2, Actor::new(2, [0.; 3]));
    let mut events = runtime(program(&setup, &[0x20ff]), resources, world);
    events.step().unwrap();
    assert_eq!(events.memory().read(0x20, Width::S32).unwrap(), 12);
    assert_eq!(events.world.actors[&2].animation.as_ref().unwrap().slot, 24);
    events.step().unwrap();
    assert_eq!(events.world.actors[&2].position, [16., 0., 0.]);
}

#[test]
fn animation_release_rebinds_the_same_slot_with_the_requested_blend() {
    let code = script(&[
        (Call::YieldCommand, &[0, 1]),
        (Call::ConfigureActorAnimation, &[2, -1, 12, 8, 8]),
        (Call::ConfigureActorAnimation, &[2, 0, 0, 3, 0]),
        (Call::SetActorPosition, &[2, 100, 200, 0]),
        (Call::YieldCommand, &[0, 1]),
    ]);
    let mut resources = ResourceLibrary::default();
    resources.models.insert(2, model([12], 32));
    let mut world = GameWorld::default();
    world.actors.insert(2, Actor::new(2, [0.; 3]));
    let mut events = runtime(program(&code, &[0x20ff]), resources, world);
    events.step().unwrap();
    let actor = &events.world.actors[&2];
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
        let code = script(&[
            (Call::ConfigureActorAnimation, &[2, -1, outgoing_slot, 0, 8]),
            (Call::YieldCommand, &[0, release_tick]),
            (Call::ConfigureActorAnimation, &[2, 0, 0, 20, 0]),
            (Call::YieldCommand, &[7, 2]),
            (Call::SetActorPosition, &[2, 100, 0, 0]),
        ]);
        let mut resources = ResourceLibrary::default();
        resources.models.insert(2, model([12, 116], 60));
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
        let mut events = runtime(program(&code, &[0x20ff]), resources, world);
        assert_eq!(events.world.actors[&2].autonomy.unwrap().remaining, 59);
        steps(&mut events, release_tick as u32);
        let actor = &events.world.actors[&2];
        let ai = actor.autonomy.unwrap();
        assert_eq!((ai.activity, ai.initialized), release_phase);
        assert!(!actor.scripted_animation);
        assert_eq!(actor.animation.as_ref().unwrap().slot, release_slot);

        // Immediate rebinding adds the requested blend and the full idle clip.
        steps(&mut events, wait_ticks - 1);
        assert_eq!(events.world.actors[&2].position, [0.; 3]);
        events.step().unwrap();
        let actor = &events.world.actors[&2];
        let idle = actor.animation.as_ref().unwrap();
        assert_eq!((idle.slot, idle.blend_ticks), (116, idle_blend));
        assert_eq!(actor.position, [100., 0., 0.]);
    }
}

#[test]
fn battle_animation_loops_from_the_requested_tail_without_changing_field_units() {
    for (battle, loop_start) in [(true, 2000), (false, 10)] {
        let code = script(&[
            (Call::ConfigureActorAnimation, &[17, -1, 34, 1, 1]),
            (Call::SetActorAnimationProperty, &[17, 6, loop_start]),
        ]);
        let mut resources = ResourceLibrary::default();
        resources.models.insert(17, model([34], 44));
        let mut world = GameWorld::default();
        world.actors.insert(17, Actor::new(17, [0.; 3]));
        if battle {
            world.battle_event = Some(battle_event::State::new(45.).unwrap());
        }
        let mut events = runtime(program(&code, &[0x20ff]), resources, world);
        assert_eq!(
            events.world.actors[&17]
                .animation
                .as_ref()
                .unwrap()
                .loop_start,
            20.
        );
        steps(&mut events, 45);
        for _ in 0..100 {
            events.step().unwrap();
            let animation = events.world.actors[&17].animation.as_ref().unwrap();
            assert!((20. ..=44.).contains(&animation.sample(events.tick(), 0, 44.)));
        }
    }
}

#[test]
fn eraser_rate_preserves_the_scripted_impact_cue() {
    // Play slot 80 at rate 50, wait 40 updates, then emit the impact cue.
    // The rate advances a quarter source frame per update; immediate binding
    // adds one sample, so impact occurs at frame 10.25.
    let mut code = Vec::new();
    native(
        &mut code,
        Call::ConfigureActorAnimation,
        &[100, -1, 80, 1, 8],
    );
    native(&mut code, Call::SetActorAnimationProperty, &[100, 0, 50]);
    code.push(0x3000);
    native(&mut code, Call::YieldCommand, &[0, 40]);
    native(&mut code, Call::PlaySound, &[236, 0, 255, 255]);
    native(
        &mut code,
        Call::CreateEffectObject,
        &[0, 180, 80, -635, 140, 0, 0, 0, 0, 10, 75, -1, 0, 0],
    );
    code.extend([0x3000, 0x20ff]);
    let mut resources = scene_resources();
    let sound_key = resources
        .library
        .as_ref()
        .unwrap()
        .native_key::<resonance_content::sound::Definition>(236)
        .unwrap();
    resources.models.insert(68196, model([80], 70));
    let mut world = GameWorld::default();
    world.actors.insert(100, Actor::new(68196, [0.; 3]));
    let mut events = runtime(program(&code, &[0x20ff]), resources, world);
    steps(&mut events, 39);
    assert!(events.world.billboards.is_empty());
    assert!(events.world.audio_commands.is_empty());
    events.step().unwrap();
    let animation = events.world.actors[&100].animation.as_ref().unwrap();
    assert!((0. ..70.).contains(&animation.sample(events.tick(), 0, 70.)));
    assert_eq!(
        events.world.billboards.values().next().unwrap().born,
        events.tick() + 1
    );
    assert!(matches!(
        events.world.audio_commands.as_slice(),
        [AudioCommand::Named(NamedAudioCommand::Sound { sound, .. })] if sound == &sound_key
    ));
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
        steps(&mut events, 2);
        assert_eq!(
            events.world.billboards.len() + events.world.refractions.len(),
            1
        );
        events.step().unwrap();
        assert!(events.world.billboards.is_empty() && events.world.refractions.is_empty());
    }
}

#[test]
fn reversed_laser_strips_present_their_birth_before_size_retirement() {
    // The room rebuilds these short-lived strips every update. Opposite beam
    // directions use opposite signed dimensions around the same midpoint.
    for (property, width, height) in [(123, -650., 15.), (124, 15., -730.)] {
        let code = script(&[
            (
                Call::CreateParticle,
                &[70, 1, 0, 0, 135, 0, 0, 0, 1, 30, 0, 0, 0],
            ),
            (Call::SetEffectProperty, &[1, 123, width as i32]),
            (Call::SetEffectProperty, &[1, 124, height as i32]),
            (Call::SetEffectProperty, &[1, 144, 0]),
        ]);
        let mut events = runtime(
            program(&code, &[0x20ff]),
            Default::default(),
            Default::default(),
        );
        events.step().unwrap();
        let effect = &events.world.billboards[&1];
        assert_eq!(effect.born, events.tick());
        assert_eq!(
            effect.size,
            [width, height],
            "dimension property {property}"
        );
        assert!(effect.alpha(events.tick()) > 0.);
        events.step().unwrap();
        assert!(events.world.billboards.is_empty());
    }
}

#[test]
fn billboard_angle_is_absolute_and_independent_of_spin_and_growth() {
    for angle in [10000, -4525] {
        let code = script(&[
            (
                Call::CreateEffectObject,
                &[0, 60, 10, 20, 30, 0, 0, 0, 0, 40, 255, 0, 0, 0],
            ),
            (Call::SetEffectProperty, &[1, 134, -125]),
            (Call::SetEffectProperty, &[1, 135, 250]),
            (Call::SetEffectProperty, &[1, 143, 9000]),
            (Call::SetEffectProperty, &[1, 143, angle]),
        ]);
        let mut events = runtime(
            program(&code, &[0x20ff]),
            Default::default(),
            Default::default(),
        );
        let degrees = angle as f32 / 100.;
        assert_eq!(events.world.billboards[&1].rotation, [0., 0., degrees]);
        events.step().unwrap();
        assert_eq!(events.world.billboards[&1].rotation, [0., 0., degrees]);
        events.step().unwrap();
        let effect = &events.world.billboards[&1];
        assert_eq!(effect.rotation, [0., 0., degrees - 1.25]);
        assert_eq!(effect.angular_velocity, [0., 0., -1.25]);
        assert_eq!(effect.size, [42.5; 2]);
        assert_eq!(effect.position, [10., 20., 30.]);
    }
}
#[test]
fn script_light_updates_preserve_order_and_default_selector_alias() {
    let mut code = Vec::new();
    native(&mut code, Call::SetEffectSetting, &[-1, 7, 128, 128, 128]);
    native(&mut code, Call::SetEffectSetting, &[0, 0, 240, 240, 240]);
    native(&mut code, Call::SetEffectSetting, &[1, 0, 256, 256, 256]);
    native(&mut code, Call::SetEffectSetting, &[2, 0, 2000, 200, 180]);
    code.push(0x20ff);
    let events = runtime(
        program(&code, &[0x20ff]),
        Default::default(),
        Default::default(),
    );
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
    let mut main = Vec::new();
    native(&mut main, Call::SpawnEvent, &[42]);
    main.push(0x3000);
    native(&mut main, Call::YieldCommand, &[0, 2]);
    main.push(0x20ff);
    let mut child = Vec::new();
    native(&mut child, Call::YieldCommand, &[0, 0]);
    native(
        &mut child,
        Call::CreateSceneActor,
        &[77, 100, 200, 300, 0, 1234, 0, 0],
    );
    native(&mut child, Call::SetActorProperty, &[77, 2, 450]);
    // Preserve the previous Y returned by set_actor_property in shared data.
    child.extend([0x3000, 0x1200, 0x100, 0x1200, 0x20, 0x3010, 0x3000]);
    native(
        &mut child,
        Call::ConfigureActorAnimation,
        &[77, -1, 12, 0, 1],
    );
    native(&mut child, Call::YieldCommand, &[0, 1]);
    native(&mut child, Call::PlayCameraTrack, &[555, 0, 0]);
    child.push(0x20ff);
    let mut resources = ResourceLibrary::default();
    resources.bindings.insert(1234, (ResourceKind::Model, 99));
    resources.bindings.insert(555, (ResourceKind::Camera, 22));
    resources.models.insert(99, model([12], 30));
    let mut events = runtime(program(&main, &child), resources, Default::default());
    assert_eq!(events.world.actors[&77].position, [100., 450., 300.]);
    assert_eq!(events.memory().read(0x100, Width::S32).unwrap(), 200);
    assert!(events.world.camera.is_none());
    assert_eq!(events.active_instances(), 2);
    events.step().unwrap();
    assert_eq!(events.world.camera.as_ref().unwrap().resource, 22);
    assert_eq!(events.world.camera.as_ref().unwrap().start_tick, 1);
    assert_eq!(events.active_instances(), 1);
    events.step().unwrap();
    assert_eq!(events.active_instances(), 0);
}

#[test]
fn replacing_a_visible_model_has_no_gap_and_still_initializes_its_transform() {
    for replacement in [99, 100] {
        let main = script(&[
            (Call::CreateSceneActor, &[7, 0, 0, 0, 0, 99, 0, 0]),
            (Call::YieldCommand, &[0, 1]),
            (Call::DespawnActor, &[7]),
            (Call::SpawnSceneryActor, &[7, 0, 0, 0, 0, replacement, 0, 0]),
            (Call::SetActorProperty, &[7, 30, 200]),
            (Call::SetActorProperty, &[7, 7, 1]),
            (Call::SetActorProperty, &[7, 35, 45]),
            (Call::SetActorProperty, &[7, 7, 0]),
            (Call::SetActorProperty, &[7, 36, -30]),
            (Call::SetActorAnimationProperty, &[7, 2, 6]),
            (Call::MoveActor, &[7, 100, 0, 0, 2]),
        ]);
        let resources = ResourceLibrary {
            bindings: [
                (99, (ResourceKind::Model, 99)),
                (100, (ResourceKind::Model, 100)),
            ]
            .into(),
            models: [(99, model([12, 36], 30)), (100, model([12, 36], 30))].into(),
            ..Default::default()
        };
        let mut world = GameWorld::default();
        world.current_field =
            Some(resonance_content::field::document::Key::new("fields/scene-95").unwrap());
        let mut events = runtime(program(&main, &[0x20ff]), resources, world);
        assert!(events.world.actors[&7].visible_from > events.world.tick);
        let instance = events.world.actors[&7].instance;
        events.step().unwrap();
        let block = &events.world.actors[&7];
        assert_ne!(block.instance, instance);
        assert_eq!(block.visible_from <= events.world.tick, replacement == 99);
        assert_eq!(block.model_scale(), [2., 1., 1.]);
        assert_eq!(block.tilt_degrees(), [45., -30.]);

        let new_instance = block.instance;
        let presented = events.world.field_model_actor(7).unwrap();
        assert_eq!(presented.instance, instance);
        assert_eq!(presented.model_scale(), [1.; 3]);
        assert!(presented.field_model_pose().visible());
        events.step().unwrap();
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
    let main = script(&[
        (Call::SetActorProperty, &[7, 12, 1]),
        (Call::YieldCommand, &[0, 1]),
        (Call::SetActorProperty, &[7, 12, 0]),
        (Call::YieldCommand, &[0, 1]),
        (Call::SetActorProperty, &[7, 12, 1]),
        (Call::SetActorProperty, &[7, 12, 0]),
    ]);
    for battle in [false, true] {
        let mut world = GameWorld::default();
        world.actors.insert(7, Actor::new(7, [0.; 3]));
        if battle {
            world.battle_event = Some(battle_event::State::new(45.).unwrap());
        } else {
            world.current_field =
                Some(resonance_content::field::document::Key::new("fields/scene-217").unwrap());
            world.field_camera = Some(Default::default());
        }
        let mut resources = ResourceLibrary::default();
        resources.models.insert(7, model([12], 30));
        let mut events = runtime(program(&main, &[0x20ff]), resources, world);
        assert!(events.world.actors[&7].appearance.model_hidden);
        events.step().unwrap();
        let actor = &events.world.actors[&7];
        assert!(!actor.appearance.model_hidden);
        assert_eq!(actor.visible_from <= events.tick(), battle);
        events.step().unwrap();
        let actor = &events.world.actors[&7];
        assert!(!actor.appearance.model_hidden);
        assert!(actor.visible_from <= events.tick());
    }
}

#[test]
fn actor_attachments_start_hidden_and_script_toggles_are_instance_local() {
    let main = script(&[
        (Call::SpawnActor, &[7, 0, 0, 0, 0, 99, 0, 0]),
        (Call::SpawnActor, &[8, 0, 0, 0, 0, 99, 0, 0]),
        (Call::CreateSceneActor, &[9, 0, 0, 0, 0, 99, 0, 0]),
        (Call::SpawnInteractionActor, &[10, 0, 0, 0, 0, 99, 0, 0]),
        (Call::SetActorProperty, &[7, 18, 1]),
        (Call::YieldCommand, &[0, 1]),
        (Call::SetActorProperty, &[7, 39, -1]),
        (Call::SetActorNodeVisibility, &[7, 1, 1]),
        (Call::AttachActorToMember, &[8, 7, 0]),
        (Call::YieldCommand, &[0, 1]),
        (Call::SetActorNodeVisibility, &[7, 0, 0]),
        (Call::SetActorProperty, &[7, 39, -3]),
        (Call::AttachActorToMember, &[8, 7, -1]),
    ]);
    let mut resources = ResourceLibrary::default();
    resources.bindings.insert(99, (ResourceKind::Model, 99));
    resources.models.insert(
        99,
        ModelResource {
            names: vec!["body".into(), "optional-accessory".into()],
            hidden_nodes: [1].into(),
            ..Default::default()
        },
    );
    let mut world = GameWorld::default();
    world.current_field =
        Some(resonance_content::field::document::Key::new("fields/scene-95").unwrap());
    let mut events = runtime(program(&main, &[0x20ff]), resources, world);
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
        assert_eq!(events.world.actors[&id].appearance.hidden_nodes, [1].into());
    }
    for expected in [
        (1, [1].into(), None),
        (-1, [].into(), Some(7)),
        (-3, [0].into(), None),
        (2, [0].into(), None),
    ] {
        events.step().unwrap();
        assert_eq!(presented(&events.world), expected);
    }
    assert_eq!(events.world.actors[&8].field_model_pose().draw_layer, 1);
    assert_eq!(events.world.actors[&8].appearance.hidden_nodes, [1].into());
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
    let main = script(&[
        (Call::CreateSceneActor, &[77, 0, 0, 0, 0, 1234, 0, 0]),
        (Call::SetActorProperty, &[77, 42, 16]),
        (Call::SetActorProperty, &[77, 43, 255]),
        (Call::SetActorProperty, &[77, 44, 16]),
        (Call::YieldCommand, &[0, 3]),
        (Call::SetActorProperty, &[77, 14, 0]),
        (Call::YieldCommand, &[0, 1]),
    ]);
    let mut resources = ResourceLibrary::default();
    resources.bindings.insert(1234, (ResourceKind::Model, 99));
    resources.models.insert(99, model([], 30));
    let mut events = runtime(program(&main, &[0x20ff]), resources, Default::default());
    for _ in 0..3 {
        assert_eq!(events.world.actors[&77].tint, [16, 255, 16]);
        events.step().unwrap();
    }
    events.step().unwrap();
    assert_eq!(events.world.actors[&77].tint, [64; 3]);
}

#[test]
fn script_lighting_persists_only_when_the_actor_requests_it() {
    // Both flags disable culling, but only custom lighting retains colour.
    for property in [13, 14] {
        let mut world = GameWorld::default();
        world.insert_actor(77, Actor::new(1, [0.; 3]));
        let main = script(&[
            (Call::SetActorProperty, &[77, property, 1]),
            (Call::SetActorProperty, &[77, 42, 191]),
            (Call::YieldCommand, &[0, 1]),
            (Call::SetActorProperty, &[77, 44, 255]),
            (Call::YieldCommand, &[0, 2]),
            (Call::SetActorProperty, &[77, property, 0]),
            (Call::YieldCommand, &[0, 1]),
        ]);
        let mut events = runtime(program(&main, &[0x20ff]), Default::default(), world);
        assert_eq!(events.world.actors[&77].tint, [191, 64, 64]);
        events.step().unwrap();
        let red = if property == 14 { 191 } else { 64 };
        assert_eq!(events.world.actors[&77].tint, [red, 64, 255]);
        events.step().unwrap();
        let held = if property == 14 {
            [191, 64, 255]
        } else {
            [64; 3]
        };
        assert_eq!(events.world.actors[&77].tint, held);
        events.step().unwrap();
        events.step().unwrap();
        assert_eq!(events.world.actors[&77].tint, [64; 3]);
    }
}

#[test]
fn custom_ambient_modulation_follows_opacity_on_actor_updates() {
    let mut world = GameWorld::default();
    world.insert_actor(20, Actor::new(164, [0.; 3]));
    assert!(world.actors[&20].ambient_modulation_enabled());
    let main = script(&[
        (Call::SetActorProperty, &[20, 14, 1]),
        (Call::YieldCommand, &[0, 2]),
        (Call::SetActorProperty, &[20, 8, 128]),
        (Call::YieldCommand, &[0, 2]),
        (Call::SetActorProperty, &[20, 8, 255]),
        (Call::YieldCommand, &[0, 1]),
    ]);
    let mut events = runtime(program(&main, &[0x20ff]), Default::default(), world);
    // Scripts write after the actor update, so the enable bit changes next tick.
    assert!(events.world.actors[&20].ambient_modulation_enabled());
    events.step().unwrap();
    assert!(!events.world.actors[&20].ambient_modulation_enabled());
    events.step().unwrap();
    assert_eq!(events.world.actors[&20].opacity, 128);
    assert!(!events.world.actors[&20].ambient_modulation_enabled());
    events.step().unwrap();
    assert!(events.world.actors[&20].ambient_modulation_enabled());
    events.step().unwrap();
    assert_eq!(events.world.actors[&20].opacity, 255);
    assert!(events.world.actors[&20].ambient_modulation_enabled());
    events.step().unwrap();
    assert!(!events.world.actors[&20].ambient_modulation_enabled());
}

#[test]
fn clearing_custom_lighting_retains_ambient_enable_state() {
    for (opacity, next_opacity) in [(128, 255), (255, 128)] {
        let mut world = GameWorld::default();
        world.insert_actor(20, Actor::new(164, [0.; 3]));
        let main = script(&[
            (Call::SetActorProperty, &[20, 14, 1]),
            (Call::SetActorProperty, &[20, 8, opacity]),
            (Call::YieldCommand, &[0, 2]),
            (Call::SetActorProperty, &[20, 14, 0]),
            (Call::YieldCommand, &[0, 2]),
            (Call::SetActorProperty, &[20, 8, next_opacity]),
            (Call::YieldCommand, &[0, 2]),
        ]);
        let mut events = runtime(program(&main, &[0x20ff]), Default::default(), world);
        events.step().unwrap();
        let enabled = opacity != 255;
        assert_eq!(
            events.world.actors[&20].ambient_modulation_enabled(),
            enabled
        );
        events.step().unwrap();
        assert!(!events.world.actors[&20].keeps_script_lighting());
        for _ in 0..3 {
            events.step().unwrap();
            assert_eq!(
                events.world.actors[&20].ambient_modulation_enabled(),
                enabled
            );
        }
        assert_eq!(i32::from(events.world.actors[&20].opacity), next_opacity);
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
        let mut world = GameWorld::default();
        world.insert_actor(1, Actor::new(1, [0.; 3]));
        let mut prop = Actor::new(model, [0.; 3]);
        prop.native_resource = Some(model);
        world.insert_actor(77, prop);
        let resources = ResourceLibrary {
            halve_actor_tint_writes: steam,
            ..Default::default()
        };
        let events = runtime(program.clone(), resources, world);
        assert_eq!(events.world.actors[&77].tint, expected);
        assert_eq!(
            events.memory().read(0x20, Width::S32).unwrap(),
            if steam { 24 } else { 48 }
        );
    }
}

#[test]
fn actor_color_channels_apply_the_imported_write_scale_only_on_assignment() {
    for (channel, halve_actor_tint_writes) in (42..=44).flat_map(|c| [(c, false), (c, true)]) {
        let mut world = GameWorld::default();
        world.insert_actor(77, Actor::new(131077, [0.; 3]));
        let mut code = Vec::new();
        native(&mut code, Call::GetActorProperty, &[77, channel]);
        code.extend([0x3000, 0x1200, 0x100, 0x1200, 0x20, 0x3010, 0x3000]);
        native(&mut code, Call::SetActorProperty, &[77, channel, 191]);
        code.extend([0x3000, 0x1200, 0x104, 0x1200, 0x20, 0x3010, 0x3000]);
        native(&mut code, Call::SetActorProperty, &[77, channel, 256]);
        code.extend([0x3000, 0x1200, 0x108, 0x1200, 0x20, 0x3010, 0x3000]);
        native(&mut code, Call::GetActorProperty, &[77, channel]);
        code.push(0x20ff);
        let resources = ResourceLibrary {
            halve_actor_tint_writes,
            ..Default::default()
        };
        let events = runtime(program(&code, &[0x20ff]), resources, world);
        assert_eq!(events.memory().read(0x100, Width::S32).unwrap(), 64);
        assert_eq!(events.memory().read(0x104, Width::S32).unwrap(), 64);
        let (previous, current) = if halve_actor_tint_writes {
            (95, 128)
        } else {
            (191, 0)
        };
        assert_eq!(events.memory().read(0x108, Width::S32).unwrap(), previous);
        assert_eq!(events.memory().read(0x20, Width::S32).unwrap(), current);
        assert_eq!(events.world.actors[&77].tint[(channel - 42) as usize], 0);
    }
}

#[test]
fn a_script_can_enable_culling_for_an_initially_unculled_actor() {
    for property in [13, 14] {
        let mut actor = Actor::new(1, [0.; 3]);
        actor.cull_outside_view = false;
        let mut world = GameWorld::default();
        world.insert_actor(1, actor);
        let code = script(&[(Call::SetActorProperty, &[1, property, 0])]);
        let events = runtime(program(&code, &[0x20ff]), Default::default(), world);
        assert!(events.world.actors[&1].cull_outside_view);
        assert_eq!(events.memory().read(0x20, Width::S32).unwrap(), 1);
    }
}

#[test]
fn depth_property_returns_the_previous_bit_and_changes_presentation_state() {
    let mut code = Vec::new();
    native(
        &mut code,
        Call::CreateSceneActor,
        &[77, 0, 0, 0, 0, 1234, 0, 0],
    );
    native(&mut code, Call::SetActorProperty, &[77, 46, 3]); // Low bit enables read-only depth.
    code.extend([0x3000, 0x1200, 0x100, 0x1200, 0x20, 0x3010, 0x3000]);
    native(&mut code, Call::YieldCommand, &[0, 1]);
    native(&mut code, Call::SetActorProperty, &[77, 46, 2]); // Clear low bit restores writes.
    code.extend([0x3000, 0x1200, 0x104, 0x1200, 0x20, 0x3010, 0x3000, 0x20ff]);
    let mut resources = ResourceLibrary::default();
    resources.bindings.insert(1234, (ResourceKind::Model, 99));
    resources.models.insert(99, ModelResource::default());
    let mut events = runtime(program(&code, &[0x20ff]), resources, Default::default());
    assert!(!events.world.actors[&77].depth_write);
    assert_eq!(events.memory().read(0x100, Width::S32).unwrap(), 0);
    events.step().unwrap();
    assert!(events.world.actors[&77].depth_write);
    assert_eq!(events.memory().read(0x104, Width::S32).unwrap(), 1);
}

#[test]
fn runtime_cannot_continue_after_a_failed_update() {
    let mut code = Vec::new();
    native(&mut code, Call::YieldCommand, &[0, 1]);
    code.extend([0x20f0, 0x20ff]);
    let mut events = runtime(
        program(&code, &[0x20ff]),
        Default::default(),
        Default::default(),
    );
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
    let mut main = Vec::new();
    native(&mut main, Call::SpawnEvent, &[42]);
    main.push(0x3000);
    native(
        &mut main,
        Call::ConfigureDialogue,
        &[0, 4, -2, 200, 0, 0, 0, 1],
    );
    native(&mut main, Call::YieldCommand, &[2, 0]);
    native(&mut main, Call::ConfigureRendering, &[0, 7]);
    main.push(0x20ff);
    let mut child = Vec::new();
    native(&mut child, Call::YieldCommand, &[0, 1]);
    native(&mut child, Call::ConfigureRendering, &[1, 9]);
    child.push(0x20ff);
    let program = program_with_dialogue(
        &main,
        &child,
        2,
        42,
        r#"empty = j"\0"; body = j"Wake up!\0";"#,
    );
    let mut events = runtime(program, Default::default(), Default::default());
    let dialogue = events.world.dialogue[&0].operation.clone();
    dialogue.advance(8).unwrap(); // Text is ready; dismissal is still pending.
    steps(&mut events, 10);
    assert_eq!(events.world.texture_bindings.get(&1), Some(&9));
    assert!(!events.world.texture_bindings.contains_key(&0));
    dialogue.complete(None).unwrap();
    events.step().unwrap();
    assert!(!events.world.texture_bindings.contains_key(&0));
    events.step().unwrap();
    assert_eq!(events.world.texture_bindings.get(&0), Some(&7));
    assert_eq!(events.active_instances(), 0);
    assert!(dialogue.complete(None).is_err());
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
        let mut code = Vec::new();
        native(
            &mut code,
            Call::ConfigureDialogue,
            &[1, 0, -2, 7, 0, 0, 0, 1],
        );
        // Start at line 3 and include requests extending beyond the text.
        native(&mut code, Call::ShowChoice, &[1, 3, last, 30, flags]);
        code.extend([0x3000, 0x1200, 0x100, 0x1200, 0x20, 0x3010, 0x3000]);
        native(&mut code, Call::ConfigureRendering, &[0, 42]);
        code.push(0x20ff);
        let lines = format!(r#"empty = j"\0"; choice = j"{heading}One\nTwo\nThree\0";"#);
        let program = program_with_dialogue(&code, &[0x20ff], 2, 42, &lines);
        let mut events = runtime(program, Default::default(), Default::default());
        let lines = events.world.choices[&1].selection.lines().unwrap();
        assert_eq!(
            lines.selected_line,
            ((flags & 0xff) as u8).min(5) - 1 - offset
        );
        assert_eq!(
            (lines.first_line, lines.last_line),
            (2 - offset, 4 - offset)
        );
        steps(&mut events, 4);
        assert!(events.world.texture_bindings.is_empty());
        let choice = events.world.choices.get_mut(&1).unwrap();
        choice.selection.lines_mut().unwrap().selected_line = selected_message_line - 1 - offset;
        let callback = choice.clone();
        choice.finish(reason).unwrap();
        events.step().unwrap();
        assert!(events.world.texture_bindings.is_empty());
        events.world.dialogue[&1].operation.complete(None).unwrap();
        events.step().unwrap();
        assert!(events.world.texture_bindings.is_empty());
        events.step().unwrap();
        assert_eq!(
            events.memory().read(0x100, Width::S32).unwrap(),
            i32::from(selected_message_line)
        );
        assert_eq!(
            events.memory().read(0x24, Width::S32).unwrap(),
            expected_reason
        );
        assert_eq!(events.world.texture_bindings[&0], 42);
        assert_eq!(events.active_instances(), 0);
        assert!(callback.finish(reason).is_err());
        events.cancel();
        assert!(events.world.choices.is_empty());
    }
}

#[test]
fn replacing_a_choice_window_invalidates_its_waiting_callback() {
    let mut main = Vec::new();
    native(&mut main, Call::SpawnEvent, &[42]);
    main.push(0x3000);
    native(
        &mut main,
        Call::ConfigureDialogue,
        &[1, 0, -2, 7, 0, 0, 0, 0],
    );
    native(&mut main, Call::ShowChoice, &[1, 1, 1, 0, 0x100]);
    main.push(0x20ff);
    let child = script(&[
        (Call::YieldCommand, &[0, 1]),
        (Call::ConfigureDialogue, &[1, 0, -2, 7, 0, 0, 0, 0]),
    ]);
    let program = program_with_dialogue(&main, &child, 2, 42, r#"empty = j"\0";"#);
    let mut events = runtime(program, Default::default(), Default::default());
    let old = events.world.choices[&1].clone();
    events.step().unwrap();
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
        let main = script(&[
            (Call::YieldCommand, &[0, 1]),
            (Call::YieldCommand, &[14, 0]),
            (Call::ConfigureRendering, &[0, 1]),
            (Call::YieldCommand, &[15, 0]),
            (Call::ConfigureRendering, &[1, 2]),
        ]);
        let mut events = runtime(
            program(&main, &[0x20ff]),
            Default::default(),
            Default::default(),
        );
        let completion = feedback.then(|| Arc::new(AtomicBool::new(false)));
        events.world.voice = Some(resonance_events::VoicePlayback {
            resource: NativeValue::Scalar(655379),
            completion: completion.clone(),
            end_tick: Some(10),
        });
        for _ in 0..if stop_early { 4 } else { 9 } {
            events.step().unwrap();
        }
        assert_eq!(
            events.world.texture_bindings.len(),
            1,
            "decoded voice is ready, but its end wait must remain blocked"
        );
        if stop_early {
            events.world.voice = None;
        }
        if let Some(done) = completion {
            steps(&mut events, 3);
            assert_eq!(events.world.texture_bindings.len(), 1);
            done.store(true, Ordering::Release);
        }
        events.step().unwrap();
        assert_eq!(events.world.texture_bindings.len(), 1);
        events.step().unwrap();
        assert_eq!(events.world.texture_bindings.len(), 2);
    }
}

#[test]
fn satisfied_service_waits_preserve_separate_resume_updates() {
    let main = script(&[
        (Call::YieldCommand, &[15, 0]),
        (Call::ConfigureRendering, &[0, 1]),
        (Call::YieldCommand, &[15, 0]),
        (Call::ConfigureRendering, &[1, 2]),
    ]);
    let mut events = runtime(
        program(&main, &[0x20ff]),
        Default::default(),
        Default::default(),
    );
    assert!(events.world.texture_bindings.is_empty());
    events.step().unwrap();
    assert_eq!(events.world.texture_bindings.len(), 1);
    events.step().unwrap();
    assert_eq!(events.world.texture_bindings.len(), 2);
    assert_eq!(events.active_instances(), 0);
}

#[test]
fn voice_commands_ignore_unqualified_ids_and_honor_playback_waits() {
    let voice = 0xa0001;
    let main = script(&[
        (Call::PlayVoice, &[24]),
        (Call::PlayVoice, &[voice]),
        (Call::YieldCommand, &[15, 0]),
        (Call::PlayVoice, &[-1]),
    ]);
    let mut world = GameWorld::default();
    world.voice_durations = Arc::new([(voice as u32, 4)].into());
    let mut events = runtime(program(&main, &[0x20ff]), scene_resources(), world);
    assert!(events.world.movie.is_none());
    assert_eq!(
        events.world.voice.as_ref().unwrap().resource,
        NativeValue::Scalar(voice)
    );
    steps(&mut events, 2);
    assert!(events.active_instances() > 0);
    steps(&mut events, 4);
    assert_eq!(events.active_instances(), 0);
    assert!(events.world.voice.is_none());
    assert!(matches!(events.world.audio_commands.as_slice(),
        [resonance_events::AudioCommand::Named(NamedAudioCommand::Voice { sound, .. }), resonance_events::AudioCommand::StopVoice] if sound.as_str()=="audio/sounds/scene-voice"));
}

#[test]
fn cancelling_a_scene_stops_its_scripts_and_invalidates_movie_callbacks() {
    let main = script(&[
        (Call::PlayMovieBlocking, &[8]),
        (Call::YieldCommand, &[15, 0]),
        (Call::ConfigureRendering, &[0, 1]),
    ]);
    let mut events = runtime(
        program(&main, &[0x20ff]),
        scene_resources(),
        Default::default(),
    );
    let callback = events.world.movie.as_ref().unwrap().operation.clone();
    events.cancel();
    assert!(callback.complete(None).is_err());
    events.step().unwrap();
    assert_eq!(events.active_instances(), 0);
    assert!(events.world.texture_bindings.is_empty());
}

#[test]
fn changing_fields_moves_globals_but_retires_locals_actors_and_callbacks() {
    use symphonia_script_vm::Memory;
    let main = script(&[
        (Call::ChangeField, &[340, -719, -371, 0, 0]),
        (Call::ConfigureRendering, &[0, 99]),
    ]);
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
    let global = resources
        .namespace()
        .unwrap()
        .native_asset("field", 340)
        .unwrap();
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
    let mut events = EventRuntime::with_state(
        program(&main, &[0x20ff]),
        Arc::new(resources),
        world,
        memory,
    )
    .unwrap();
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
    assert!(events.world.event_flags.contains(&27));
    assert_eq!(events.memory().read(0x800, Width::S32).unwrap(), 123);
    events.cancel();
    assert!(callback.complete(None).is_err());
    assert_eq!(events.active_instances(), 0);
    assert!(events.world.field_transition.is_none());
    let (world, memory) = persistent.into_world();
    assert_eq!(world.tick, 47);
    assert_eq!(world.random_state, 0x12345678);
    assert!(world.event_flags.contains(&27));
    assert!(world.actors.is_empty());
    assert_eq!(memory.read(0x40, Width::S32).unwrap(), 123);
    assert_eq!(memory.read(0x3fc, Width::S32).unwrap(), 123);
    assert_eq!(memory.read(0x400, Width::S32).unwrap(), 0);
    assert_eq!(memory.read(0x800, Width::S32).unwrap(), 0);

    let mut child = EventRuntime::with_state(
        program(&[0x20ff], &[0x20ff]),
        Default::default(),
        world,
        memory,
    )
    .unwrap();
    child.set_global(16, -1).unwrap();
    child.set_global(255, i32::MAX).unwrap();
    events.copy_script_globals(&child).unwrap();
    assert_eq!(events.memory().read(0x3c, Width::S32).unwrap(), 123);
    assert_eq!(events.memory().read(0x40, Width::S32).unwrap(), -1);
    assert_eq!(events.memory().read(0x3fc, Width::S32).unwrap(), i32::MAX);
    assert_eq!(events.memory().read(0x400, Width::S32).unwrap(), 123);
    assert_eq!(events.memory().read(0x800, Width::S32).unwrap(), 123);
}

#[test]
fn settled_camera_follows_the_previous_pose_until_a_command_retargets_it() {
    let mut actor = Actor::new(1, [0.; 3]);
    actor.motion = Some(ActorMotion {
        target: [100., 0., 0.],
        speed: 4.,
    });
    let mut world = GameWorld::default();
    world.controlled_actor = 1;
    world.input_enabled = true;
    world.actors.insert(1, actor);
    let mut rig = camera::CameraRig::default();
    rig.current_mut().follow = true;
    rig.current_mut().anchor_to_actor = true;
    rig.position_rate = 8.;
    rig.target_rate = 8.;
    rig.snap_follow_view(&world.actors);
    world.field_camera = Some(rig);
    let child = script(&[(Call::SetCameraTargetOffset, &[0, 0, 80])]);
    let mut events = runtime(
        program(&[0x20ff], &child),
        ResourceLibrary::default(),
        world,
    );
    for step in 0..2 {
        events.step().unwrap();
        let rig = events.world.field_camera.as_ref().unwrap();
        assert_eq!(rig.target, [step as f32 * 4., 0., 0.]);
        assert_eq!(events.world.actors[&1].position[0], (step + 1) as f32 * 4.);
        assert!(rig.settled());
    }
    events.world.actors.get_mut(&1).unwrap().motion = None;
    assert!(events.trigger(42, true).unwrap());
    events.step().unwrap();
    events.step().unwrap();
    let rig = events.world.field_camera.as_ref().unwrap();
    assert_eq!(rig.target, [8., 0., 10.]);
    assert!(!rig.settled());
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
    world.field_camera = Some(camera::CameraRig::default());
    world
        .field_camera
        .as_mut()
        .unwrap()
        .current_mut()
        .position_bounds = [[-50., 50.]; 3];
    let events = runtime(program(&code, &[0x20ff]), scene_resources_for([332]), world);
    let current = events.world.field_camera.as_ref().unwrap();
    assert_eq!(current.current().angles, [0.; 3]);
    assert_eq!(current.current().offset, [0.; 3]);
    assert_eq!(current.current().position_bounds, [[-50., 50.]; 3]);
    assert_eq!(current.position_rate, 6.);
    let entry = events
        .world
        .field_transition
        .as_ref()
        .unwrap()
        .camera
        .as_ref()
        .unwrap();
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
        let code = script(&[
            (Call::SelectCamera, &[-1]),
            (Call::SetCameraTargetActor, &[20]),
            (Call::SetCameraTargetActor, &[actor]),
            (Call::ChangeField, &[332, 0, 0, 0, 0]),
        ]);
        let mut world = controlled_world();
        world.controlled_actor = 1;
        world.actors.insert(1, Actor::new(1, [0.; 3]));
        world.actors.insert(20, Actor::new(20, [100., 200., 300.]));
        let events = runtime(program(&code, &[0x20ff]), scene_resources_for([332]), world);
        let entry = events
            .world
            .field_transition
            .as_ref()
            .unwrap()
            .camera
            .as_ref()
            .unwrap();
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
        runtime(
            program(&script(calls), &[0x20ff]),
            Default::default(),
            world,
        )
    };
    let alpha = |events: &EventRuntime| events.world.fade.as_ref().unwrap().alpha(events.tick());
    for mode in [1, 3] {
        let mut events = start(&[(Call::SetTransitionMode, &[mode, 20])], 0.);
        // Hole VI311/312/320/330: state and video both show the first opacity
        // step on the command's own update.
        for elapsed in 0..20 {
            if let Some(expected) = match elapsed {
                0 => Some(13.8),
                1 => Some(26.6),
                9 => Some(129.),
                19 => Some(255.),
                _ => None,
            } {
                assert!((alpha(&events) - expected).abs() < 0.0001);
                assert_eq!(alpha(&events) as u8, expected as u8);
            }
            events.step().unwrap();
        }
        assert_eq!(events.world.fade.as_ref().unwrap().white, mode == 3);
    }
    for (mode, from, expected) in [
        (0, 255., 229.5),
        (1, 0., 26.6),
        (2, 255., 229.5),
        (3, 0., 26.6),
    ] {
        let events = start(&[(Call::SetTransitionMode, &[mode, 0])], from);
        assert_eq!(events.world.fade.as_ref().unwrap().duration, 10);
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
    events.step().unwrap();
    assert!((alpha(&events) - 26.6).abs() < 0.0001);
    events.step().unwrap();
    let fade = events.world.fade.as_ref().unwrap();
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
    let mut events = start(&[(Call::SetTransitionMode, &[4, 10])], 0.);
    assert_eq!(
        alpha(&events),
        0.,
        "image dissolve must not raise a black overlay"
    );
    assert_eq!(
        events
            .world
            .scene_dissolve
            .as_ref()
            .unwrap()
            .alpha(events.tick()),
        255.
    );
    steps(&mut events, 5);
    assert!(
        (events
            .world
            .scene_dissolve
            .as_ref()
            .unwrap()
            .alpha(events.tick())
            - 127.)
            .abs()
            < 0.001
    );
    steps(&mut events, 5);
    assert_eq!(
        events
            .world
            .scene_dissolve
            .as_ref()
            .unwrap()
            .alpha(events.tick()),
        0.
    );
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
    let code = script(&[(Call::ReturnFieldControl, &[0]), (Call::SetEventBit, &[42])]);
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
        let mut events = runtime(program(&code, &[0x20ff]), Default::default(), world);
        assert!(!events.world.event_flags.contains(&42));
        assert!(events.control_handoff_pending());
        if opacity < 1. {
            assert!(events.player_has_control());
            assert_eq!(events.world.brightness(), 1.);
            assert_eq!(events.world.fade.as_ref().unwrap().duration, 0);
            // A new event taking control must not be overwritten when this
            // supervisor resumes after its already completed handoff.
            events.world.input_enabled = false;
            events.step().unwrap();
            assert!(!events.world.input_enabled);
        } else {
            assert!(!events.player_has_control());
            for _ in 0..9 {
                events.step().unwrap();
                assert!(!events.world.input_enabled);
            }
            events.step().unwrap();
            assert!(events.player_has_control());
        }
        assert!(events.world.event_flags.contains(&42));
        assert!(!events.control_handoff_pending());
    }
}

#[test]
fn model_contact_cull_command_swaps_signed_mode_and_resets_with_a_field_world() {
    for (input, expected) in [(1, 1), (257, 1), (-1, -1)] {
        let setup = script(&[(Call::FieldSystem, &[22, input])]);
        let restore = script(&[(Call::FieldSystem, &[22, 0])]);
        let world = controlled_world();
        assert_eq!(world.model_contact_distance_cull, 0);
        let mut events = runtime(program(&setup, &restore), Default::default(), world);
        assert_eq!(events.world.model_contact_distance_cull, expected);
        assert_eq!(events.memory().read(0x20, Width::S32).unwrap(), 0);
        events.world.event_flags.insert(200);
        let (next_field, _) = events.persistent_state().unwrap().into_world();
        assert_eq!(next_field.model_contact_distance_cull, 0);
        assert!(next_field.event_flags.contains(&200));
        assert!(events.trigger(42, true).unwrap());
        events.step().unwrap();
        assert_eq!(events.world.model_contact_distance_cull, 0);
        assert_eq!(
            events.memory().read(0x20, Width::S32).unwrap(),
            i32::from(expected)
        );
    }
    assert_eq!(GameWorld::default().model_contact_distance_cull, 0);
}

#[test]
fn frame_feedback_can_be_enabled_and_restored_by_scripts() {
    let setup = script(&[(Call::FieldSystem, &[18, 2])]);
    let restore = script(&[(Call::FieldSystem, &[18, 0])]);
    let mut events = runtime(
        program(&setup, &restore),
        Default::default(),
        controlled_world(),
    );
    assert_eq!(events.world.frame_feedback, 2);
    assert_eq!(events.memory().read(0x20, Width::S32).unwrap(), 0);
    assert!(events.trigger(42, true).unwrap());
    events.step().unwrap();
    assert_eq!(events.world.frame_feedback, 0);
    assert_eq!(events.memory().read(0x20, Width::S32).unwrap(), 2);
}

#[test]
fn door_exit_owns_control_and_finishes_its_pose_sound_and_hinge_before_handoff() {
    use resonance_content::field::{Door, FIELD_SERVICE_MOTION_RESOURCE_BASE};
    use resonance_events::animation::slot;
    let code = script(&[(Call::ChangeField, &[340, -762, -642, 0, 180])]);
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
    resources.models.insert(
        1,
        model([slot::IDLE, slot::EVENT_IDLE, slot::EVENT_WALK], 60),
    );
    let mut door_animation = Animation::new(FIELD_SERVICE_MOTION_RESOURCE_BASE + 1, 20, 56, 0);
    door_animation.source = animation::AnimationSource::Resource;
    resources
        .models
        .get_mut(&1)
        .unwrap()
        .service_motions
        .insert(
            resonance_content::field::ServiceMotion::OpenDoor,
            door_animation,
        );
    let mut world = GameWorld::default();
    world.current_field =
        Some(resonance_content::field::document::Key::new("fields/scene-95").unwrap());
    world.controlled_actor = 1;
    world.input_enabled = true;
    world.actors.insert(1, Actor::new(1, [0.; 3]));
    world.actors.insert(
        999_996,
        Actor::new(resonance_content::field::SCENERY_RESOURCE_BASE, [0.; 3]),
    );
    let mut events = runtime(program(&code, &[0x20ff]), resources, world);
    assert!(events.world.actors[&1].animation.is_none());
    let mut contact = None;
    for update in 1..=100 {
        assert!(!events.player_has_control());
        events.step().unwrap();
        let actor = &events.world.actors[&1];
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
        if !events.world.audio_commands.is_empty() {
            assert!(contact.is_none(), "door cue repeated");
            let animation = events.world.actors[&1].animation.as_ref().unwrap();
            assert_eq!(animation.resource, FIELD_SERVICE_MOTION_RESOURCE_BASE + 1);
            assert!(animation.elapsed(events.tick(), 0) >= 24.);
            assert!(matches!(
                events.world.audio_commands.as_slice(),
                [AudioCommand::Sound { id: 30, .. }]
            ));
            contact = Some(events.tick());
            assert!(
                (events.world.fade.as_ref().unwrap().alpha(events.tick()) - (1. + 256. / 33.))
                    .abs()
                    < 0.0001
            );
            events.world.audio_commands.clear();
        }
        if let Some(contact) = contact {
            let elapsed = events.tick() - contact;
            if (1..=3).contains(&elapsed) {
                let hinge = &events.world.actors[&999_996].appearance.bone_adjustments[&255];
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
            assert_eq!(
                events.world.fade.as_ref().unwrap().alpha(events.tick()),
                255.
            );
            let hinge = &events.world.actors[&999_996].appearance.bone_adjustments[&255];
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
    for (slot, (call, args)) in [
        (Call::GetActorProperty, &[999999, 1][..]),
        (Call::GetActorProperty, &[1, 4][..]),
        (Call::GetActorProperty, &[77, 4][..]),
        (Call::GetActorProperty, &[1, 8][..]),
        (Call::SetActorProperty, &[1, 15, 150][..]),
        (Call::GetActorProperty, &[1, 15][..]),
        (Call::SetActorProperty, &[1, 15, 200][..]),
        (Call::GetActorProperty, &[999999, 57][..]),
        (Call::SetActorProperty, &[1, 58, 255][..]),
        (Call::GetActorProperty, &[1, 58][..]),
        (Call::GetActorProperty, &[1, 59][..]),
        (Call::GetActorProperty, &[77, 57][..]),
        (Call::SetActorProperty, &[1, 38, 0][..]),
        (Call::GetActorProperty, &[1, 38][..]),
        (Call::SetActorProperty, &[1, 40, 3][..]),
        (Call::GetActorProperty, &[1, 40][..]),
    ]
    .into_iter()
    .enumerate()
    {
        native(&mut code, call, args);
        code.extend([
            0x3000,
            0x1200,
            0x100 + slot as u16 * 4,
            0x1200,
            0x20,
            0x3010,
            0x3000,
        ]);
    }
    code.push(0x20ff);
    let mut resources = ResourceLibrary::default();
    resources.models.insert(
        1,
        ModelResource {
            toon_lighting: true,
            ..Default::default()
        },
    );
    let events = runtime(program(&code, &[0x20ff]), resources, world);
    assert_eq!(
        (0..16)
            .map(|i| events.memory().read(0x100 + i * 4, Width::S32).unwrap())
            .collect::<Vec<_>>(),
        [
            -12, 42, 0, 255, 600, 150, 150, 27, 37, 37, 41, 0, 1, 0, 0, 1
        ]
    );
    assert_eq!(events.world.actors[&1].autonomy.unwrap().radius, 200.);
    assert!(events.world.actors[&1].appearance.secondary_motion_disabled);
}

#[test]
fn movement_speed_property_changes_an_active_move_and_survives_arrival() {
    const MOVEMENT_SPEED: i32 = 5;
    let setup = script(&[
        (Call::MoveActor, &[2, 25, 0, 0, i32::MIN | 4]),
        (Call::SetActorProperty, &[2, MOVEMENT_SPEED, 3]),
        (Call::YieldCommand, &[4, 2]),
        (Call::GetActorProperty, &[2, MOVEMENT_SPEED]),
    ]);
    let mut world = GameWorld::default();
    let mut actor = Actor::new(2, [0.; 3]);
    actor.autonomy = Some(Autonomy::new(Behavior::Stationary, 0., actor.position));
    world.insert_actor(2, actor);
    let mut events = runtime(program(&setup, &[0x20ff]), Default::default(), world);
    // The setter returns the truncated previous rate, including timed moves.
    assert_eq!(events.memory().read(0x20, Width::S32).unwrap(), 6);
    events.step().unwrap();
    assert_eq!(events.world.actors[&2].position, [3., 0., 0.]);
    steps(&mut events, 12);
    assert_eq!(events.world.actors[&2].position, [25., 0., 0.]);
    assert!(events.world.actors[&2].motion.is_none());
    assert_eq!(events.memory().read(0x20, Width::S32).unwrap(), 3);
}

#[test]
#[ignore = "requires locally cooked party and equipment definitions; no devices"]
fn actor_luck_commands_reroll_once_and_read_equipment_bonuses_without_a_field_actor() {
    let session = Arc::new(common::session(&asset_root()));
    let data = session.rules.as_ref().unwrap().clone();
    let library = session.namespace.as_ref().unwrap().clone();
    let mut party = party::Party::new(&session, Default::default()).unwrap();
    party.members[0].luck = 14;
    party.members[0].equipment = std::array::from_fn(|_| None);
    party.members[5].luck = 25;
    party.members[5].equipment = std::array::from_fn(|_| None);
    party.members[5].equipment[4] = Some(library.native_key(420).unwrap()); // Rabbit's Foot adds 30 derived luck.
    let mut world = GameWorld::default();
    world.party = Some(party);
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
    let events = runtime(
        program(&code, &[0x20ff]),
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
    assert_eq!(events.world.party.as_ref().unwrap().members[5].luck, 29);
}

#[test]
#[ignore = "requires locally cooked character names and party definitions; no devices"]
fn dialogue_names_use_cooked_companion_names_and_saved_renames_but_reject_unknown_ids() {
    use resonance_events::dialogue::TextToken;
    let files = common::files(&asset_root());
    let mut text = resonance_content::session::GameText::load(&files).unwrap();
    assert_eq!(text.characters.len(), 10);
    let library = files.library().unwrap().clone();
    assert_eq!(
        text.characters[&library
            .native_key::<resonance_content::characters::Entry>(10)
            .unwrap()],
        "Noishe"
    );
    let session = resonance_content::session::SessionData::load(&files).unwrap();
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
        let mut world = GameWorld::default();
        world.party = Some(party.clone());
        let code = script(&[(Call::ConfigureDialogue, &[0, 64, -1, 1, 0, 0, 0, body])]);
        EventRuntime::with_state(
            program_with_dialogue(&code, &[0x20ff], 2, 42, lines),
            resources.clone(),
            world,
            Default::default(),
        )
    };
    let events = run(1).unwrap();
    let dialogue = &events.world.dialogue[&0];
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
    for (slot, (call, args)) in [
        (Call::GetActorProperty, &[id, 62][..]),
        (Call::SetActorProperty, &[id, 62, 258][..]),
        (Call::GetActorProperty, &[id, 62][..]),
        (Call::SetActorProperty, &[id, 30, 150][..]),
        (Call::SetActorProperty, &[id, 31, -50][..]),
        (Call::SetActorProperty, &[id, 32, 200][..]),
        (Call::SetActorProperty, &[id, 37, -45][..]),
        (Call::SetActorProperty, &[id, 42, 300][..]),
        (Call::SetActorProperty, &[id, 43, -1][..]),
        (Call::SetActorProperty, &[id, 44, 64][..]),
        (Call::SetActorProperty, &[id, 8, 0][..]),
        (Call::SetActorProperty, &[id, 4, 180][..]),
    ]
    .into_iter()
    .enumerate()
    {
        native(&mut code, call, args);
        code.extend([
            0x3000,
            0x1200,
            0x100 + slot as u16 * 4,
            0x1200,
            0x20,
            0x3010,
            0x3000,
        ]);
    }
    native(&mut code, Call::YieldCommand, &[0, 2]);
    native(&mut code, Call::DespawnActor, &[id]);
    code.push(0x20ff);
    let mut resources = ResourceLibrary::default();
    resources.bindings.insert(38, (ResourceKind::Overlay, 900));
    let steam = runtime(
        program(&code, &[0x20ff]),
        ResourceLibrary {
            halve_actor_tint_writes: true,
            ..resources.clone()
        },
        Default::default(),
    );
    assert_eq!(steam.memory().read(0x11c, Width::S32).unwrap(), 255);
    assert_eq!(steam.world.overlays[&id].rgba, [150, 0, 32, 0]);
    let mut events = runtime(program(&code, &[0x20ff]), resources, Default::default());
    for (slot, previous) in [0, 0, 2, 100, 100, 100, 30, 255, 128, 0, 0, -45]
        .into_iter()
        .enumerate()
    {
        assert_eq!(
            events
                .memory()
                .read(0x100 + slot as u16 * 4, Width::S32)
                .unwrap(),
            previous
        );
    }
    let overlay = &events.world.overlays[&id];
    let OverlayKind::Sprite(sprite) = &overlay.kind else {
        panic!()
    };
    assert_eq!(
        (sprite.image, sprite.depth, sprite.scale),
        (2, 12, [1.5, -0.5, 2.])
    );
    assert_eq!(overlay.rgba, [44, 255, 64, 0]);
    assert_eq!(overlay.size, [-1, 72]);
    assert_eq!(overlay.resource, 900);
    assert_eq!(events.world.actors[&id].resource, None);
    events.step().unwrap();
    let actor = &events.world.actors[&id];
    assert_eq!((actor.heading, actor.target_heading), (-45., 180.));
    assert!(actor.visible);
    assert_eq!(events.world.overlays[&id].alpha(events.world.tick), 200);
    events.step().unwrap();
    assert!(!events.world.overlays.contains_key(&id));
    assert!(!events.world.actors.contains_key(&id));
}

#[test]
fn sprite_overlay_fades_advance_on_ticks_and_stop_without_removing_the_actor() {
    let id = 77;
    let code = script(&[
        (
            Call::CreateOverlay,
            &[id, 38, 0, 0, -1, -1, 0, 255, 255, 255, 120, 4, 0],
        ),
        (Call::YieldCommand, &[0, 4]),
        (Call::SetActorProperty, &[id, 15, -40]),
        (Call::YieldCommand, &[0, 5]),
        (Call::SetActorProperty, &[id, 8, 60]),
        (Call::SetActorProperty, &[id, 15, 30]),
    ]);
    let mut resources = ResourceLibrary::default();
    resources.bindings.insert(38, (ResourceKind::Overlay, 900));
    let mut events = runtime(program(&code, &[0x20ff]), resources, Default::default());
    for (tick, alpha) in [0, 0, 30, 60, 90, 120, 80, 40, 0, 0, 0, 30, 60]
        .into_iter()
        .enumerate()
    {
        if tick > 0 {
            events.step().unwrap();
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
    assert!(events.world.actors[&id].visible);
    assert_eq!(events.world.overlays[&id].rgba[3], 60);
}

#[test]
fn numbered_world_cinematics_keep_the_following_scene_and_retire_the_caller() {
    for args in [[516, 416, 3615, -659, 396, 0], [518, 3001, 271, 0, 0, 6]] {
        let code = script(&[
            (Call::PlayWorldCinematic, &args),
            (Call::SetEventBit, &[100]),
        ]);
        let resources = scene_resources();
        let library = resources.library.as_ref().unwrap().clone();
        let mut events = runtime(program(&code, &[0x20ff]), resources, GameWorld::default());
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
        steps(&mut events, 120);
        assert!(!events.world.event_flags.contains(&100));
        assert!(request.operation.is_pending());
        events.cancel();
        assert_eq!(
            request.operation.progress().outcome,
            Some(Outcome::Cancelled)
        );
        assert!(!events.world.event_flags.contains(&100));
        assert!(request.operation.complete(None).is_err());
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
        for (call, args) in [
            (Call::SetCameraProperty, vec![3, 1]),
            (Call::SetCameraProperty, vec![4, 1]),
            (Call::SetCameraOrbit, vec![333, 0, 42, 1746 - 400]),
            (Call::SetCameraTargetOffset, vec![0, 0, 87]),
            (Call::SetCameraProperty, vec![9, 909]),
            (Call::SetCameraProperty, vec![15, -130]),
            (Call::SetCameraProperty, vec![13, 1535]),
            (Call::SetCameraProperty, vec![19, 719]),
            (Call::SetCameraProperty, vec![8, -517]),
            (Call::SetCameraProperty, vec![14, -1317]),
            (Call::SetCameraProperty, vec![10, -2200]),
            (Call::SetCameraProperty, vec![16, -1049]),
            (Call::SetCameraProperty, vec![11, 795]),
            (Call::SetCameraProperty, vec![17, 1951]),
        ] {
            native(&mut code, call, &args);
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
        runtime(program(&code, &[0x20ff]), Default::default(), world)
    };
    let mut events = build(true);
    let mut control = build(false);
    assert_eq!(events.memory().read(0x100, Width::S32).unwrap(), 2100);
    assert_eq!(events.memory().read(0x10c, Width::S32).unwrap(), 1);
    for _ in 0..8 {
        let rig = events.world.field_camera.as_ref().unwrap();
        let baseline = control.world.field_camera.as_ref().unwrap();
        assert!(rig.motion.is_none());
        assert_eq!(rig.dormant_motion.as_ref().unwrap().fov.value, 21.);
        assert!(!rig.dormant_motion.as_ref().unwrap().fov.settled());
        assert_eq!(rig.selected, baseline.selected);
        assert_eq!(rig.position, baseline.position);
        assert_eq!(rig.target, baseline.target);
        assert_eq!(rig.fov_degrees(), baseline.fov_degrees());
        assert_eq!(rig.fov_degrees(), 27.);
        // Dormant state does not alter serialized ordinary-camera settings.
        assert_eq!(
            serde_json::to_value(rig.settings(1).unwrap()).unwrap(),
            serde_json::to_value(baseline.settings(1).unwrap()).unwrap()
        );
        for runtime in [&mut events, &mut control] {
            runtime.world.actors.get_mut(&1).unwrap().position[0] += 5.;
            runtime.step().unwrap();
        }
    }
    steps(&mut events, 20);
    assert_eq!(events.memory().read(0x104, Width::S32).unwrap(), 2100);
    assert_eq!(events.memory().read(0x108, Width::S32).unwrap(), 2700);
    let rig = events.world.field_camera.as_ref().unwrap();
    assert_eq!(rig.motion.as_ref().unwrap().fov.value, 27.);
    assert!(rig.motion.as_ref().unwrap().fov.settled());
    assert!(rig.dormant_motion.is_none());

    for args in [
        [7, 0, i32::MIN | 1, 0, 0, 0],
        [7, 2800, 0, 0, 0, 0],
        [3, 1, 0, 0, 0, 0],
        [20, 0, 0, 0, 0, 0],
    ] {
        let code = script(&[(Call::CameraPathCommand, &args)]);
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
    let code = script(&[
        (Call::SelectCamera, &[-2]),
        (Call::CameraPathCommand, &[0, 1, 0, 0, 0, 0]),
        (Call::CameraPathCommand, &[9, 106, 0, 0, 0, 0]),
        (Call::CameraPathCommand, &[2, 0, 0, 0, 0, 0]),
        (Call::ReadResultRegister, &[0]),
        (Call::YieldCommand, &[0, 1]),
        (Call::CameraPathCommand, &[2, 0, 0, 0, 0, 0]),
        (Call::ReadResultRegister, &[0]),
    ]);
    let mut events = runtime(program(&code, &[0x20ff]), Default::default(), world);
    assert_eq!(events.memory().read(0x20, Width::S32).unwrap(), 1);
    events.step().unwrap();
    assert_eq!(events.memory().read(0x20, Width::S32).unwrap(), 0);
    let rig = events.world.field_camera.as_ref().unwrap();
    let path = rig.motion.as_ref().unwrap();
    assert_eq!(path.mode, 1);
    assert_eq!(path.target, [-10., 0., -10.]);
    assert_eq!(path.angles.value, [45., 0., 270.]);
}

#[test]
fn camera_paths_take_over_tracks_and_new_tracks_restore_playback() {
    let mut key = resonance_content::CameraKey::looking_at(0., [200., 300., 400.], [0.; 3]);
    key.orientation = [0., 0., 0., 1.];
    let setup = script(&[
        (Call::PlayCameraTrack, &[555, 0, 0]),
        (Call::SelectCamera, &[-2]),
        (Call::CameraPathCommand, &[0, 1, 0, 0, 0, 0]),
        (Call::CameraPathCommand, &[3, 9, 8, 7, i32::MIN | 1, 0]),
        (Call::CameraPathCommand, &[14, 90, 0, 0, i32::MIN | 1, 0]),
    ]);
    let resources = ResourceLibrary {
        bindings: [(555, (ResourceKind::Camera, 22))].into(),
        camera_tracks: [(
            22,
            resonance_content::camera_motion::CameraMotion::from_keys(&[
                key.clone(),
                resonance_content::CameraKey {
                    time: 4.,
                    ..key.clone()
                },
            ])
            .unwrap(),
        )]
        .into(),
        ..Default::default()
    };
    let resume = script(&[(Call::PlayCameraTrack, &[555, 0, 0])]);
    let mut events = runtime(program(&setup, &resume), resources, controlled_world());
    steps(&mut events, 3);
    let camera = events.world.field_camera.as_ref().unwrap();
    assert_eq!(camera.position, [9., 8., 7.]);
    assert_eq!(camera.target, [9., 1008., 7.]);
    assert_eq!(camera.up, [0., 0., 1.]);
    assert_eq!(camera.orientation, None);
    assert!(events.trigger(42, true).unwrap());
    steps(&mut events, 2);
    let camera = events.world.field_camera.as_ref().unwrap();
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
    steps(&mut events, 3);
    assert!(events.is_active(handle));
    steps(&mut events, 8);
    assert!(!events.is_active(handle));
}

#[test]
fn camera_tracks_hold_mapped_positions_then_resume_and_loop() {
    let setup = script(&[
        (Call::PlayCameraTrack, &[555, 1, 1]),
        (Call::MapCameraTrackPosition, &[0, 0, -100, 300, 0, 0, 0, 0]),
    ]);
    let resume = script(&[
        (Call::ConfigureCameraTrack, &[4, 100]),
        (Call::ConfigureCameraTrack, &[0, 0]),
        (Call::YieldCommand, &[0, 60]),
        (Call::ConfigureCameraTrack, &[10, 0]),
    ]);
    let resources = ResourceLibrary {
        bindings: [(555, (ResourceKind::Camera, 22))].into(),
        camera_tracks: [(
            22,
            resonance_content::camera_motion::CameraMotion::from_keys(&[
                resonance_content::CameraKey::looking_at(0., [0.; 3], [0., 10., 0.]),
                resonance_content::CameraKey::looking_at(20., [40., 0., 0.], [0., 10., 0.]),
            ])
            .unwrap(),
        )]
        .into(),
        ..Default::default()
    };
    let mut world = controlled_world();
    world.field_camera = Some(Default::default());
    let mut events = runtime(program(&setup, &resume), resources, world);
    steps(&mut events, 10);
    assert_eq!(
        events.world.field_camera.as_ref().unwrap().position,
        [10., 0., 0.]
    );
    assert!(events.trigger(42, true).unwrap());
    steps(&mut events, 31);
    // The native visit publishes frame 19.5 before advancing to query frame 20.
    assert_eq!(
        events.world.field_camera.as_ref().unwrap().position,
        [39., 0., 0.]
    );
    let camera = events.world.camera.as_ref().unwrap();
    assert_eq!(camera.frame(), 20.);
    assert!(!camera.finished());
    steps(&mut events, 30);
    assert_eq!(
        events.world.field_camera.as_ref().unwrap().position,
        [29., 0., 0.]
    );
    assert_eq!(events.world.camera.as_ref().unwrap().frame(), 15.);
    assert_eq!(events.memory().read(0x20, Width::S32).unwrap(), 1);

    // A mod can take over a looping scenario track without knowing its resource.
    let task = field_task(
        "script field; use game::camera; pub task main() {
            camera::set_orbit(0, 0, 500);
            await camera::wait();
        }",
    );
    let handle = events.start_authored(task, "test::main", &[]).unwrap();
    steps(&mut events, 6);
    assert!(!events.is_active(handle));
    assert_eq!(
        events.world.field_camera.as_ref().unwrap().position,
        [0., -500., 0.]
    );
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
        let setup = script(&[(Call::GetActorHeading, &[999999])]);
        let movement = script(&[
            (call, &arguments),
            (Call::IsActorMoving, &[999999]),
            (Call::YieldCommand, &[4, 999999]),
            (Call::IsActorMoving, &[999999]),
        ]);
        let mut events = runtime(program(&setup, &movement), Default::default(), world);
        assert_eq!(events.memory().read(0x20, Width::S32).unwrap(), 270);
        assert!(events.trigger(42, true).unwrap());
        events.step().unwrap();
        assert_eq!(events.memory().read(0x20, Width::S32).unwrap(), 1);
        steps(&mut events, 30);
        assert_eq!(events.memory().read(0x20, Width::S32).unwrap(), 0);
        assert!(
            events.world.actors[&2]
                .position
                .into_iter()
                .zip([30., 0., 0.])
                .all(|(actual, expected)| (actual - expected).abs() < 0.001)
        );
    }
}

#[test]
fn scenery_motion_layers_pause_and_clear_independently() {
    let code = script(&[
        (Call::ResolveScriptResource, &[123]),
        (
            Call::ConfigureSceneryAnimation,
            &[999996, -1, -65536, 3, 100, 2],
        ),
        (
            Call::ConfigureSceneryAnimation,
            &[999996, 0, -65536, 0, 100, 8],
        ),
        (Call::SeekSceneryAnimation, &[1, -1, 5]),
        (Call::SetSceneryAnimationRate, &[1, -1, 250]),
        (Call::SetSceneryAnimationRate, &[1, 0, 200]),
    ]);
    let mut world = GameWorld::default();
    world.current_field =
        Some(resonance_content::field::document::Key::new("fields/scene-95").unwrap());
    world.actors.insert(999996, Actor::new(1, [0.; 3]));
    let resources = ResourceLibrary {
        models: [(1, ModelResource::default())].into(),
        animations: [(123, model([12], 20).clips)].into(),
        ..Default::default()
    };
    let clear = script(&[
        (Call::ClearSceneryAnimation, &[999996, -1]),
        (Call::YieldCommand, &[0, 1]),
        (Call::ClearSceneryAnimation, &[1, 0]),
    ]);
    let mut events = runtime(program(&code, &clear), resources, world);
    steps(&mut events, 30);
    let actor = &events.world.actors[&999996];
    let paused = actor.animation.as_ref().unwrap();
    assert_eq!(paused.sample(events.tick(), 0, 20.), 10.);
    assert_eq!(paused.script_rate(), 2.5);
    assert_eq!(
        actor.scenery_animations[&0].sample(events.tick(), 0, 20.),
        20.
    );
    events.world.input_enabled = true;
    assert!(events.trigger(42, true).unwrap());
    events.step().unwrap();
    let actor = &events.world.actors[&999996];
    assert!(actor.animation.is_none());
    assert_eq!(
        actor.scenery_animations[&0].sample(events.tick(), 0, 20.),
        20.
    );
    events.step().unwrap();
    assert!(events.world.actors[&999996].scenery_animations.is_empty());
    let actor = events.world.field_model_actor(999996).unwrap();
    assert!(actor.scenery_animations.contains_key(&0));
    events.step().unwrap();
    let actor = events.world.field_model_actor(999996).unwrap();
    assert!(actor.scenery_animations.is_empty());
}

#[test]
fn enemy_contact_uses_its_event_key_and_publishes_the_symbol_identity_once() {
    let main = script(&[(
        Call::SpawnEnemyActor,
        &[90, 0, 0, 50, 0, 0, 0, 2, 4, 42, 1, 0, 1, 1, 600, 0],
    )]);
    let child = script(&[(Call::SetEventBit, &[123]), (Call::YieldCommand, &[0, 2])]);
    let world = controlled_world();
    let resources = enemy_resources();
    let mut events = runtime(program_kind(&main, &child, 0), resources, world);
    assert!(events.contact_enemy(90).unwrap());
    assert!(!events.contact_enemy(90).unwrap());
    // Contact already owns the foreground event; it must not fabricate a ring stun.
    let enemy = events.world.actors[&90].enemy.as_ref().unwrap();
    assert_eq!(enemy.pause_ticks, 0);
    assert!(enemy.stun_effect().is_none());
    assert_eq!(events.memory().read(0x24, Width::S32).unwrap(), 90);
    events.step().unwrap();
    assert!(events.world.event_flags.contains(&123));
    assert!(!events.player_has_control());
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
    let first = library
        .native_key::<resonance_content::characters::Entry>(1)
        .unwrap();
    let owner = library
        .native_key::<resonance_content::characters::Entry>(5)
        .unwrap();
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
    let main = script(&[
        (
            Call::SpawnEnemyActor,
            &[90, 0, 0, 50, 0, 0, 0, 2, 4, 42, 1, 0, 1, 1, 600, 0],
        ),
        (Call::PlayMovieBlocking, &[8]),
    ]);
    let child = script(&[(Call::SetEventBit, &[123]), (Call::YieldCommand, &[0, 2])]);
    let mut events = runtime(program_kind(&main, &child, 0), resources, world);
    let contact_position = events.world.actors[&90].position;
    let rng = events.world.random_state;
    assert!(events.world.blocked_by_movie());
    assert!(!events.contact_enemy(90).unwrap());
    assert_eq!(events.world.random_state, rng);
    let movie = events.world.movie.as_ref().unwrap();
    movie.operation.complete(None).unwrap();
    assert!(!events.contact_enemy(90).unwrap());
    assert!(events.player_has_control());
    events.world.party.as_mut().unwrap().formation = vec![first];
    assert!(!events.world.event_flags.contains(&123));
    let enemy = events.world.actors[&90].enemy.as_ref().unwrap();
    assert_eq!(enemy.pause_ticks, 0);
    assert!(enemy.stun_effect().is_none());
    events.step().unwrap();
    assert_eq!(events.world.billboards.len(), 1);
    let (&id, disc) = events.world.billboards.first_key_value().unwrap();
    assert_eq!(disc.recipe, CAMERA_DISC_SPRITE);
    assert_eq!(disc.position, [12., -4., 105.]);
    assert_eq!(disc.rgba[..3], [32, 48, 80]);
    assert_eq!((disc.size, disc.alpha(events.tick())), ([372.; 2], 64.));
    steps(&mut events, 7);
    let disc = &events.world.billboards[&id];
    assert_eq!((disc.size, disc.alpha(events.tick())), ([148.; 2], 95.));
    events.step().unwrap();
    assert!(events.world.billboards.is_empty());

    // Contact stays suppressed through tick 29 even after Sheena leaves the formation.
    for _ in 0..20 {
        assert!(!events.contact_enemy(90).unwrap());
        events.step().unwrap();
    }
    let actor = &events.world.actors[&90];
    assert_eq!(actor.position, contact_position);
    let walk = actor.animation.as_ref().unwrap();
    assert_eq!(walk.slot, animation::slot::WALK);
    assert!(walk.elapsed(events.tick(), 0) > 0.);
    assert!(!events.contact_enemy(90).unwrap());

    // On the last tick of grace the enemy can turn toward its scripted destination.
    let [x, y, z] = contact_position;
    let destination = [x + 2., y, z];
    let actor = events.world.actors.get_mut(&90).unwrap();
    actor.face(0.);
    actor.motion = Some(ActorMotion {
        target: destination,
        speed: 2.,
    });
    events.step().unwrap();
    let actor = &events.world.actors[&90];
    assert_eq!(actor.position, contact_position);
    assert!(actor.heading > 0. && actor.heading <= 90.);
    assert!(!events.world.event_flags.contains(&123));
    assert!(events.contact_enemy(90).unwrap());
    events.step().unwrap();
    assert_eq!(events.world.actors[&90].position, destination);
    assert!(events.world.event_flags.contains(&123));
}

#[test]
fn animation_frame_wait_resumes_at_the_authored_frame_before_clip_end() {
    let code = script(&[
        (Call::WaitActorAnimationFrame, &[1, 3]),
        (Call::SetEventBit, &[123]),
    ]);
    let mut actor = Actor::new(1, [0.; 3]);
    actor.scripted_animation = true;
    actor.animation = Some(Animation::new(1, 12, 30, 0));
    let mut world = GameWorld::default();
    world.actors.insert(1, actor);
    let mut events = runtime(
        program(&code, &[0x20ff]),
        ResourceLibrary {
            models: [(1, model([12], 30))].into(),
            ..Default::default()
        },
        world,
    );
    steps(&mut events, 5);
    assert!(!events.world.event_flags.contains(&123));
    steps(&mut events, 3);
    assert!(events.world.event_flags.contains(&123));
    assert!(events.tick() < 30);
}

#[test]
fn screen_copy_passes_are_independent_and_return_their_previous_depth() {
    let code = script(&[
        (Call::ConfigureScreenCopy, &[0, 12345]),
        (Call::ConfigureScreenCopy, &[1, 17890]),
        (Call::YieldCommand, &[0, 2]),
        (Call::ConfigureScreenCopy, &[4, 0]),
        (Call::YieldCommand, &[0, 2]),
        (Call::ConfigureScreenCopy, &[1, 0]),
    ]);
    let mut events = runtime(
        program(&code, &[0x20ff]),
        ResourceLibrary::default(),
        GameWorld::default(),
    );
    assert_eq!(events.world.screen_copy_depth, [123.45, 178.9]);
    steps(&mut events, 2);
    assert_eq!(events.world.screen_copy_depth, [174., 178.9]);
    assert_eq!(events.memory().read(0x20, Width::S32).unwrap(), 12345);
    steps(&mut events, 2);
    assert_eq!(events.world.screen_copy_depth, [174., 0.]);
}

#[test]
fn ring_station_runs_its_interaction_and_keeps_glows_bounded() {
    let main = script(&[(Call::CreateRingStation, &[42, 0, 0, 0, 13, 1])]);
    let child = script(&[(Call::YieldCommand, &[0, 120]), (Call::SetEventBit, &[123])]);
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
    assert!(events.has_interaction(42));
    assert!(events.interact(42).unwrap());
    steps(&mut events, 4);
    assert!(!events.world.event_flags.contains(&123));
    assert!(events.world.billboards.values().any(|p| p.recipe == 7));
    steps(&mut events, 30);
    assert!(!events.world.event_flags.contains(&123));
    assert!(!events.player_has_control());
    assert!(events.world.billboards.values().any(|p| p.recipe == 7));
    steps(&mut events, 70);
    assert!(!events.world.event_flags.contains(&123));
    assert!(!events.player_has_control());
    assert!(!events.world.billboards.values().any(|p| p.recipe == 7));
    steps(&mut events, 150);
    assert!(events.world.event_flags.contains(&123));
    assert!(events.player_has_control());
    assert!(events.world.actors[&42].ring_station);
    assert!((4..=24).contains(&events.world.billboards.len()));

    // A transfer must stop when its player is replaced, even if the actor ID is reused.
    assert!(events.interact(42).unwrap());
    steps(&mut events, 4);
    events.world.insert_actor(1, Actor::new(1, [0., -60., 0.]));
    steps(&mut events, 120);
    assert!(events.player_has_control());

    let actor = events.world.authored_actor(42).unwrap();
    let task = events
        .start_authored(
            station,
            "field::station::interact",
            &[NativeValue::Scalar(actor)],
        )
        .unwrap();
    steps(&mut events, 16);
    assert!(
        events
            .world
            .billboards
            .values()
            .any(|p| p.operation.as_ref().is_some_and(Operation::is_pending))
    );
    events.cancel_authored(task).unwrap();
    assert!(!events.world.billboards.values().any(|p| {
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
    let mut words = vec![
        16u16, 0, 0, 2, 0, 0, 0, 102, 0, 1, 0, 0, 0, 103, 0, 1, 0x20ff,
    ];
    words.extend(script(&[(Call::GetEventActor, &[])]));
    let bytes: Vec<_> = words.into_iter().flat_map(u16::to_be_bytes).collect();
    let mut events = runtime(
        Arc::new(Program::decode(&bytes).unwrap()),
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
        assert!(events.interact(target).unwrap());
        steps(&mut events, 6);
        assert_eq!(events.memory().read(0x20, Width::S32).unwrap(), target);
        assert_eq!(events.world.event_flags.contains(&43), wrapped);
        assert!(events.player_has_control());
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
    let child = script(&[
        (Call::GetEventActor, &[]),
        (Call::EnableMappedInput, &[]),
        (Call::YieldCommand, &[0, 2]),
        (Call::GetEventActor, &[]),
    ]);
    let world = controlled_world();
    let mut events = runtime(
        program_record(&[0x20ff], &child, 0, 102),
        Default::default(),
        world,
    );
    start_authored_interaction(&mut events, "test::main");
    events.step().unwrap();
    assert_eq!(events.memory().read(0x20, Width::S32).unwrap(), 102);
    assert!(!events.world.input_enabled);
    steps(&mut events, 2);
    assert!(!events.world.event_flags.contains(&43));
    events.step().unwrap();
    assert!(events.world.event_flags.contains(&43));
    assert!(!events.world.event_flags.contains(&44));
    assert!(!events.player_has_control());
    steps(&mut events, 2);
    assert!(events.world.event_flags.contains(&44));
    assert!(events.player_has_control());
    assert_eq!(events.active_instances(), 0);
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
    let callback = script(&[
        (Call::SetEventBit, &[90]),
        (Call::EnableMappedInput, &[]),
        (Call::YieldCommand, &[0, 6]),
        (Call::SetEventBit, &[91]),
    ]);
    for (delay, replace) in [(1, false), (5, false), (5, true), (12, false)] {
        let mut world = GameWorld::default();
        world.input_enabled = true;
        let mut events = runtime(
            // Main retires into a slot before the authored parent. Late callbacks
            // must reserve control even when their VM won't run until next update.
            program_record(&script(&[(Call::YieldCommand, &[0, 5])]), &callback, 0, 102),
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
        steps(&mut events, 3);
        if delay == 1 {
            assert!(events.world.event_flags.contains(&90));
            assert!(!events.player_has_control()); // Recovery cannot unlock the callback.
        } else {
            assert!(events.player_has_control());
            let other = events
                .start_authored(authored.clone(), "test::other", &[])
                .unwrap();
            steps(&mut events, 7);
            assert!(events.is_active(other));
            assert!(!events.world.event_flags.contains(&90)); // Callback waits for the other owner.
        }
        if replace {
            // The queued callback must never run on a new occupant of the slot.
            events.world.insert_actor(102, Actor::new(2, [0.; 3]));
            steps(&mut events, 12);
            assert!(!events.world.event_flags.contains(&90));
            assert!(!events.is_active(root));
            assert!(events.player_has_control());
            continue;
        }
        for _ in 0..30 {
            if events.world.event_flags.contains(&91) {
                break;
            }
            events.step().unwrap();
            if events.tick() > delay as u32 {
                assert!(
                    !events.player_has_control() || events.world.event_flags.contains(&91),
                    "delay {delay}, tick {}",
                    events.tick()
                );
            }
        }
        assert!(events.world.event_flags.contains(&91));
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
    let child = script(&[
        (Call::DisableMappedInput, &[]),
        (Call::ConfigureDialogue, &[0, 4, -2, 4, 0, 0, 0, 1]),
        (Call::YieldCommand, &[2, 0]),
        (Call::SetEventBit, &[99]),
    ]);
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
        events.step().unwrap();
        let dialogue = events.world.dialogue[&0].operation.clone();
        assert!(events.world.mapped_input_disabled);
        if entry == "test::main" {
            events.cancel_authored(handle).unwrap();
        } else {
            events.step().unwrap(); // Parent returns without joining the callback's owner.
        }
        assert!(!events.world.mapped_input_disabled);
        assert_eq!(dialogue.progress().outcome, Some(Outcome::Cancelled));
        assert!(events.world.dialogue.is_empty());
        assert_eq!(events.active_instances(), 0);
        events.step().unwrap();
        assert!(events.world.event_flags.is_empty());
        assert!(events.player_has_control());
    }
}

fn interaction_with_screen(child: &[u16]) -> (EventRuntime, i32) {
    let resources = modeled_party_resources();
    let mut world = controlled_world();
    let session = resources.session_data.as_ref().unwrap();
    world.party = Some(party::Party::new(session, Default::default()).unwrap());
    let mut events = runtime(program_record(&[0x20ff], child, 0, 102), resources, world);
    let handle = start_authored_interaction(&mut events, "test::main");
    events.step().unwrap();
    (events, handle)
}

#[test]
fn cancelling_a_scenario_menu_retires_the_authored_interaction() {
    use symphonia_constants::MenuCommand;
    let child = script(&[(Call::OpenMenu, &[MenuCommand::Main as i32])]);
    let (mut events, _) = interaction_with_screen(&child);
    let menu = events.world.menu_request.take().unwrap();
    events.cancel_screen(&menu.operation);
    assert_eq!(menu.operation.progress().outcome, Some(Outcome::Cancelled));
    assert_eq!(events.active_instances(), 0);
    assert!(events.player_has_control());
    events.step().unwrap();
    assert!(!events.world.event_flags.contains(&43));
}

#[test]
fn cancelling_the_interaction_withdraws_its_game_over_request() {
    use symphonia_constants::SessionCommand;
    let child = script(&[(
        Call::ConfigureSession,
        &[SessionCommand::GameOver as i32, 0],
    )]);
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
    assert!(!events.world.event_flags.contains(&43));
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
        program_kind(&[0x20ff], &script(&[(Call::GetEventActor, &[])]), 0),
        Default::default(),
        world,
    );
    assert!(events.player_has_control());
    assert!(!events.interact(42).unwrap());
    events.world.insert_actor(42, Actor::new(1, [0.; 3]));
    assert!(events.interact(42).unwrap());
    events.step().unwrap();
    assert_eq!(events.memory().read(0x20, Width::S32).unwrap(), 42);
}
