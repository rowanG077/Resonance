use crate::*;

const PROGRAMS: &str = include_str!("native.tsv");

fn command_names<T: symphonia_constants::KnownId>(source: &str, prefix: &str) {
    for command in T::ALL {
        let expected = format!("{prefix}::{}", command.name());
        assert!(source.contains(&expected), "missing {expected} in {source}");
    }
}

impl Rendering {
    fn compact_source(&self) -> String {
        self.source.split_whitespace().collect::<Vec<_>>().join(" ")
    }
}

#[test]
fn sealed_save_points_name_only_the_persisted_unlock_flag() {
    let result = projections(PROGRAMS, "save_points", 4).render(Unspecified);
    let flags = result.origin("create_sealed_save_point").map(|id| {
        assert_eq!(id.domain, "story::StoryFlag");
        assert_eq!(id.parameter, "unlock_flag");
        (id.value, id.symbolic)
    });
    assert_eq!(
        flags.collect::<Vec<_>>(),
        [(850, true), (850, true), (9999, false)]
    );
}

#[test]
fn battle_music_distinguishes_automatic_encodings_from_tracks_and_stop_controls() {
    let result = projections(PROGRAMS, "battle_music", 10).render(Unspecified);
    result.omits(&["MusicControl::", "MusicId::Placeholder0"]);
}

#[test]
fn trigger_query_kinds_use_record_types_and_supplied_names() {
    let program = projections(PROGRAMS, "trigger_kinds", 6);
    let result = program.render(Unspecified);
    result.omits(&["EventKind::"]);
    let mut modules = ModuleEdits::default();
    modules
        .scenario(&program.bytes, &[("Confirmed = 3,", "ModConfirmed = 3,")])
        .shows(&["scenario::TriggerKind::ModConfirmed"]);
    modules
        .scenario(&program.bytes, &[("Touch = 1,", "")])
        .shows(&["kind: u16(1)"])
        .omits(&["EventKind::"]);
}

#[test]
fn dialogue_timer_and_yellow_flags_preserve_masks_widths_and_custom_definitions() {
    let program = projections(PROGRAMS, "dialogue_flags", 5);
    let result = program.render(Unspecified);
    result.any(|id| id.domain == "scenario::DialogueFlag" && id.value == 8704 && id.partial_mask);

    let mut modules = ModuleEdits::default();
    let custom = modules
        .scenario(
            &program.bytes,
            &[
                ("TimedClose = 1,", "Mod0xTimer = 1,"),
                ("Yellow = 512,", "ModTint = 512,"),
            ],
        )
        .shows(&[
            "scenario::DialogueFlag::Mod0xTimer",
            "scenario::DialogueFlag::ModTint",
        ]);

    let masks: Vec<_> = custom
        .domain("scenario::DialogueFlag")
        .map(|id| (id.value, id.symbolic, id.partial_mask))
        .collect();
    assert_eq!(
        masks,
        [
            (1, true, false),
            (512, true, false),
            (513, true, false),
            (8704, true, true)
        ]
    );

    let result = modules
        .scenario(
            &program.bytes,
            &[("Mod0xTimer = 1,", ""), ("ModTint = 512,", "")],
        )
        .omits(&["Mod0xTimer", "ModTint"]);
    for value in [1, 512] {
        result.identity("scenario::DialogueFlag", value, false);
    }
}

#[test]
fn emitter_parameter_properties_preserve_slots_widths_and_supplied_names() {
    let mut body = String::new();
    for slot in 0..10 {
        let property = 113 + slot;
        body.push_str(&format!(
            "result = native::set_actor_property(3001, u16({property}), -1);\n\
             result = native::get_actor_property(3001, s32({property}));\n"
        ));
    }
    body.push_str("result = native::set_actor_property(113, 123, 122); result = 113;");
    let bytes = compile_body(&body);
    let result = render(Unspecified, &bytes)
        .shows(&["actor_id: 113, property: 123, value: 122", "result = 113;"]);
    for slot in 0..10 {
        let name = format!("scenario::ActorProperty::EmitterParameter{slot}");
        result.has(&format!("u16({name})"));
        result.has(&format!("s32({name})"));
    }
    result.matching(20, |id| {
        id.domain == "scenario::ActorProperty" && id.symbolic
    });

    let mut modules = ModuleEdits::default();
    modules
        .scenario(
            &bytes,
            &[("EmitterParameter2 = 115", "CustomEmitterSlot = 115")],
        )
        .shows(&["scenario::ActorProperty::CustomEmitterSlot"])
        .omits(&["EmitterParameter2"]);

    modules
        .scenario(&bytes, &[("CustomEmitterSlot = 115,", "")])
        .shows(&["property: u16(115)"])
        .omits(&["CustomEmitterSlot"]);
}

#[test]
fn treasure_save_flags_and_gald_encoding_keep_item_and_story_domains_separate() {
    let result = projections_with(PROGRAMS, "treasure", 6, "use std::treasure;\n").render(Field);
    result
        .any(|id| id.domain == "treasure::TreasureRewardEncoding" && id.parameter == "reward_base");
    result.matching(0, |id| id.domain == "items::ItemId" && id.value == 1024);
}

#[test]
fn ordinary_spawn_domains_follow_the_field_emote_and_battle_branches() {
    let program = projections(PROGRAMS, "emotes", 3);
    let field = program.render(Field);
    field.total(4);
    field.occurrences("ActorSelector::Controlled", 1);
    field.occurrences("SorcerersRingStation", 0);

    let mut partial_sources = ModuleEdits::default();
    partial_sources.remove_enums(
        "std::scenario",
        &["ActorBehavior", "EmoteId", "ActorSelector"],
    );
    let partial = partial_sources.definitions();
    for context in [Battle, Unspecified] {
        let result = render_with(context, &program.bytes, &partial).shows(&[
            "movement_kind: u16(0)",
            "yaw: s16(13)",
            "resource_id: 999999",
            "actor_id: 999999",
            "speed_or_emote_duration: native::random_mod(",
        ]);
        result.all(|id| id.domain == "characters::CharacterId");
    }
    assert_diagnostic(
        scenario::decompile(&program.bytes, &partial, Field, ShiftJis),
        "missing std::scenario::ActorBehavior definitions",
    );
}

#[test]
fn model_node_queries_name_field_selectors_and_distinguish_names_from_body_parts() {
    let program = projections(PROGRAMS, "model_nodes", 11);
    for context in [Field, FieldScene(373)] {
        let result = program.render(context);
        result.total(13);
        result.any(|id| {
            id.native == "set_actor_node_visibility"
                && id.parameter == "actor_id"
                && id.domain == "scenario::ActorSelector"
                && id.value == 999996
        });
        result.all(|id| id.parameter != "name_index");
        result.numeric(1);
    }
    for context in [Battle, Unspecified] {
        render(context, &program.bytes)
            .shows(&[
                "actor_id: 999999",
                "body_part: scenario::BodyPartId::Spine1",
            ])
            .omits(&["scenario::ActorSelector"]);
    }
}

#[test]
fn attachment_queries_name_field_actors_and_preserve_battle_ignored_operands() {
    let program = projections(PROGRAMS, "attachments", 9);
    for context in [Field, FieldScene(511)] {
        let result = program.render(context);
        result.total(7);
        result.all(|id| id.parameter == "actor_id" && id.symbolic);
    }
    for context in [Battle, Unspecified] {
        let result = render(context, &program.bytes).shows(&["actor_id: 999999, bone_index: 84"]);
        result.total(0);
    }
}

#[test]
fn bone_rotation_and_scale_signatures_distinguish_axes_slots_and_duration() {
    let program = projections(PROGRAMS, "controllers", 7);
    for context in [Field, FieldScene(511)] {
        let result = program.render(context);
        result.matching(0, |id| id.parameter == "bone_index");
        result.total(8);
        result.numeric(1);
    }
    for context in [Battle, Unspecified] {
        render(context, &program.bytes)
            .shows(&["actor_id: 999999"])
            .omits(&["scenario::ActorSelector"]);
    }
}

#[test]
fn session_commands_type_only_consumed_toggle_values_and_keep_ignored_expressions() {
    let mut body = String::new();
    for command in [2, 3, 4, 5, 12, 15] {
        for value in [-1, 0, 1, 2, 65535] {
            body.push_str(&format!(
                "result = native::configure_session({command},{value});\n"
            ));
        }
    }
    for command in [10, 11, 13, 14, 16, 18, 19, 20] {
        body.push_str(&format!(
            "result = native::configure_session({command},0);\n"
        ));
    }
    body.push_str("result = native::configure_session(9,-1); result = native::configure_session(memory::i32[0x810],-1); result = native::configure_session(11,native::random_mod(2)); result = native::configure_session((3 + 9),u16(1));");

    let bytes = compile_body(&body);
    for context in [Field, Unspecified] {
        let result = render(context, &bytes);
        command_names::<symphonia_constants::SessionCommand>(
            &result.source,
            "command: scenario::SessionCommand",
        );
        result.prefixed(
            "value: ",
            &[
                "scenario::SessionToggle::Query",
                "scenario::SessionToggle::Disabled",
                "scenario::SessionToggle::Enabled",
                "2",
                "65535",
                "native::random_mod(",
                "u16(scenario::SessionToggle::Enabled)",
            ],
        );
        assert_contains_all(
            &result.source,
            &[
                "command: 9, value: -1",
                "command: memory::i32[0x0810], value: -1",
                "command: scenario::SessionCommand::GameClearCount, value: 0",
                "encoded(scenario::SessionCommand::LeaderLocked, 3 + 9)",
            ],
        );
        result.total(72);
        result.count("scenario::SessionToggle", 31);
        result.numeric(13);
    }
}

#[test]
fn scenery_animation_domains_follow_each_handlers_layer_routing() {
    let program = projections(PROGRAMS, "scenery", 12);
    for context in [Field, FieldScene(520)] {
        let result = program.render(context);
        result.matching(0, |id| {
            id.native != "configure_scenery_animation"
                && id.parameter == "layer"
                && matches!(id.value, 4 | 999980 | 999997 | 999998)
        });
        result.count("resources::FieldAnimationId", 3);
    }
    for context in [Battle, Unspecified] {
        render(context, &program.bytes)
            .shows(&["scenario::AnimationFlag::Once"])
            .omits(&["resources::FieldAnimationId"]);
    }
}

#[test]
fn builtin_sphere_uses_optional_selected_names_and_explicit_scene_overrides() {
    let bytes = compile_body(
        "native::spawn_actor(400, 0, 0, 0, 0, 24, 0, 0); native::spawn_actor(401, 0, 0, 0, 0, 25, 0, 0);",
    );
    for (replacement, expected) in [
        (
            "ModSphere = 24,",
            Some("resources::BuiltinFieldModelId::ModSphere"),
        ),
        ("", None),
        ("MovedSphere = 25,", None),
    ] {
        let mut modules = ModuleEdits::default();
        let resources = modules.edit("std::resources");
        assert_eq!(resources.matches("Sphere = 24,").count(), 1);
        *resources = resources.replace("Sphere = 24,", replacement);
        let result = render_with(Field, &bytes, &modules.definitions());
        if let Some(name) = expected {
            result.has(name);
        } else {
            result.occurrences("BuiltinFieldModelId", 0);
        }
        result.has("resource_id: 25");
    }
    let scene_enum = "\npub enum Field0373ModelId { CustomMarker = 24, }\n";
    let marker = "resources::Field0373ModelId::CustomMarker";
    let mut modules = ModuleEdits::default();
    modules.remove_enums("std::resources", &["BuiltinFieldModelId"]);
    render_with(Field, &bytes, &modules.definitions()).omits(&["BuiltinFieldModelId"]);

    modules.edit("std::resources").push_str(scene_enum);
    let scoped = modules.definitions();
    render_with(FieldScene(372), &bytes, &scoped).omits(&[marker]);
    render_with(FieldScene(373), &bytes, &scoped).shows(&[marker]);

    // A scene definition also takes precedence when the built-in enum exists.
    let mut modules = ModuleEdits::default();
    modules.edit("std::resources").push_str(scene_enum);
    render_with(FieldScene(373), &bytes, &modules.definitions())
        .shows(&[marker])
        .omits(&["BuiltinFieldModelId"]);
}

#[test]
fn ring_station_source_names_only_the_model_and_keeps_the_skipped_expression() {
    let program = projections(PROGRAMS, "ring_station", 6);
    for context in [Field, FieldScene(412)] {
        let result = program.render(context);
        result.total(4);
        result.all(|id| {
            id.native == "create_ring_station"
                && id.parameter == "resource_id"
                && matches!(
                    id.domain.as_str(),
                    "resources::FieldModelId" | "resources::BuiltinFieldModelId"
                )
        });
        assert_eq!(
            result
                .ids()
                .map(|id| (id.value, id.symbolic))
                .collect::<Vec<_>>(),
            [(363, true), (363, true), (60000, false), (24, true)]
        );
    }
}

#[test]
fn void_natives_are_only_valid_as_statements() {
    compile_body("native::enable_mapped_input();");
    for body in [
        "result = native::enable_mapped_input();",
        "native::enable_mapped_input() + 1;",
        "native::despawn_actor(native::enable_mapped_input());",
    ] {
        reject_body("void-call", body, "does not return a value");
    }
}

#[test]
fn sound_argument_aliases_do_not_reorder_or_escape_their_native_signature() {
    for body in [
        "native::play_sound_simple(sound_id: 30, volume: 0);",
        "native::play_sound(sound_id: 30, volume: 0, pan_offset: 90, binding_index: 0);",
        "native::play_sound(sound_id: 30, raw_velocity: 0, note: 90, channel: 0);",
        "native::set_actor_ambient_sound(actor_id: 400, sound_id: 30, channel: 127, radius: 800);",
        "native::play_sound(sound_id: 30, raw_velocity: 0, channel: 90, note: 0, note: 1);",
    ] {
        reject_body("bad-sound-label", body, "unexpected parameter");
    }
}

#[test]
fn location_caption_overlay_key_is_named_only_at_its_field_constructor() {
    let bytes = compile_body(
        "native::create_overlay(999989, -1179648, 320, 240, -1, -1, 0, 255, 255, 255, 255, 1, (25 * 8 + 15)); native::create_overlay((1000000 - 11), -1179647, 320, 240, -1, -1, 0, 255, 255, 255, 255, 1, 240); native::create_overlay(123, -1179648, 320, 240, -1, -1, 0, 255, 255, 255, 255, 1, 999989); native::despawn_actor(999989); result = 999989;",
    );
    for context in [Field, FieldScene(29), Battle, World, Skit, Unspecified] {
        let result = render(context, &bytes);
        let named = matches!(context, Field | FieldScene(_));
        result.occurrences(
            "scenario::OverlayActorId::LocationCaption",
            if named { 2 } else { 0 },
        );
        if named {
            result.has("encoded(scenario::OverlayActorId::LocationCaption, 1000000 - 11)");
        }
        assert_contains_all(
            &result.source,
            &[
                "resource: -1179648",
                "actor_id: 123",
                "depth_or_caption_hold: 999989",
                "result = 999989;",
            ],
        );
    }
}

#[test]
fn automatic_animation_keeps_ignored_flags_numeric_and_preserves_their_encodings() {
    let ignored = [
        "u16(8)",
        "s32(60)",
        "s16(16)",
        "20",
        "(4 + 16)",
        "1",
        "0",
        "-1",
        "(memory::i32[0x0814] += 1)",
    ];
    let mut body = String::new();
    for flags in ignored {
        body.push_str(&format!(
            "native::configure_actor_animation(1, 0, 0, 0, {flags});"
        ));
    }
    body.push_str(
        "native::configure_actor_animation(1, -1, 12, 0, 8);
        native::configure_actor_animation(1, memory::i32[0x0810], 12, 0, 8);",
    );
    let bytes = compile_body(&body);
    for context in [Field, FieldScene(13), World, Skit, Unspecified] {
        let result = render(context, &bytes);
        result.count("scenario::AnimationFlag", 2);
        result.occurrences("AnimationFlag::Once", 2);
        for flags in ignored {
            let bare = flags
                .strip_prefix('(')
                .and_then(|s| s.strip_suffix(')'))
                .unwrap_or(flags);
            result.has(&format!("flags: {bare}"));
        }
        result.contains("AnimationSource::Automatic", context != Unspecified);
    }
    // Battle resource0 resolves a resource directly. Its flags are consumed.
    let battle = render(Battle, &bytes)
        .shows(&["flags: u16(scenario::AnimationFlag::Once)"])
        .omits(&["AnimationSource::Automatic"]);
    battle.count("scenario::AnimationFlag", 10);
}

#[test]
fn model_animation_slots_require_the_current_model_selector() {
    let program = projections(PROGRAMS, "animation_slots", 7);
    for context in [Field, FieldScene(13), Battle, World, Skit, Unspecified] {
        let count = if matches!(context, Field | FieldScene(_)) {
            3
        } else {
            0
        };
        let result = render(context, &program.bytes);
        result.count("scenario::AnimationSlot", count);
        result.contains(
            "AnimationSource::Automatic",
            !matches!(context, Battle | Unspecified),
        );
        if count != 0 {
            program.check(&result.source);
        }
    }
}

#[test]
fn operand_context_distinguishes_resources_grid_coordinates_and_update_sentinels() {
    let mut body = String::from(
        "native::configure_dialogue(0, 0, -2, 4, 0, 0, 0, 0);
        native::configure_dialogue(0, 0, 0, 4, 0, 0, 0, 0);
        native::configure_dialogue(0, 0, -1, 201, 0, 0, 0, 0);
        native::configure_actor_animation(1, 0, 0, 0, 0);
        native::configure_actor_animation(1, -1, 12, 0, 8);
        native::configure_actor_animation(1, -1, 0, 0, 8);
        result = native::resolve_script_resource(65536);
        result = native::resolve_script_resource(131072);
        native::audio_command(-3);
        result = native::set_equipped_title(1, -1);
        result = native::get_title(999999, 0);
        result = native::get_title(4, 257);
        native::configure_ex_gem(999999, 0, -1, -1);
        native::configure_ex_gem(1, 0, 0, 1);
        native::configure_ex_gem(1, 0, memory::i32[0x810], 1);
        native::configure_ex_gem(1, 0, 1, -1);",
    );
    for attachment in -18..=-10 {
        body.push_str(&format!(
            "native::configure_dialogue(0, 0, {attachment}, 1, 0, 0, 0, 0);"
        ));
    }

    let result = render_body(Field, &body)
        .shows(&[
            "scenario::DialogueGrid::Center",
            "scenario::AnimationSlot::Idle",
            "scenario::AnimationSlot::Default",
            "resources::FieldAnimationId::LloydMotionE073",
            "resources::FieldModelId::Yggdrasill",
            "scenario::MusicControl::Resume",
            "scenario::TitleSelection::Query",
            "scenario::ExGemUpdate::Query",
            "scenario::ExGemUpdate::Clear",
            "packed_title: characters::TitleId::ColetteFledglingChosen",
        ])
        .omits(&[
            "characters::CharacterId::Raine",
            "character: scenario::ActorSelector::Controlled",
            "skill: scenario::ExGemUpdate",
            "skill: characters::ExSkillId",
        ]);
    result.matching(0, |id| id.value == 201);
    result.matching(0, |id| {
        id.native == "configure_dialogue"
            && id.parameter == "actor_id"
            && id.domain != "scenario::DialogueGrid"
    });
    result.matching(1, |id| {
        id.domain == "scenario::AnimationSlot" && id.value == 0
    });
}

#[test]
fn world_transfers_name_landmarks_without_retyping_field_coordinates() {
    let result = projections(PROGRAMS, "world_transfers", 7).render(Unspecified);
    assert_eq!(
        result
            .domain("scenario::WorldTransferId")
            .map(|id| (id.native.as_str(), id.value, id.symbolic))
            .collect::<Vec<_>>(),
        [
            ("change_field", 3000, true),
            ("change_field", 3001, true),
            ("play_world_cinematic", 3000, true)
        ]
    );
    let landmarks: Vec<_> = result
        .domain("locations::WorldLocationId")
        .map(|id| {
            (
                id.native.as_str(),
                id.parameter.as_str(),
                id.value,
                id.symbolic,
            )
        })
        .collect();
    assert_eq!(
        landmarks,
        [
            ("change_field", "x", 2, true),
            ("change_field", "x", 267, true),
            ("play_world_cinematic", "x_or_landmark", 19, true),
        ]
    );
}

#[test]
fn shared_overlay_resources_use_image_names_without_retyping_animation_sources() {
    let program = projections(PROGRAMS, "overlays", 5);
    let mut sources = ModuleEdits::default();
    let renamed = sources.replace_members(
        "std::resources",
        &[("RadialBurst = 68611", "RadialBurstForMod = 68611")],
    );
    let result = render_with(Field, &program.bytes, &renamed);
    program.check(&result.source);
    result.count("resources::FieldOverlayId", 2);
    result.any(|id| {
        id.domain == "resources::FieldModelId"
            && id.native == "configure_actor_animation"
            && id.value == 68611
            && !id.symbolic
    });

    let moved = sources.replace_members(
        "std::resources",
        &[("RadialBurstForMod = 68611", "RadialBurstForMod = 68612")],
    );
    let result = render_with(Field, &program.bytes, &moved);
    result.identity("resources::FieldOverlayId", 68611, false);
    result.has("packed_resource: resources::FieldOverlayId::RadialBurstForMod");

    sources.remove_enums("std::resources", &["FieldOverlayId"]);
    let partial = sources.definitions();
    assert_diagnostic(
        scenario::decompile(&program.bytes, &partial, Field, ShiftJis),
        "missing std::resources::FieldOverlayId definitions",
    );
}

#[test]
fn sound_default_selectors_follow_consuming_branches_and_preserve_encoding() {
    let program = projections(PROGRAMS, "sound_defaults", 18);
    let result = render(Unspecified, &program.bytes);
    program.check(&result.compact_source());
    for (domain, count) in [("scenario::SoundVolume", 6), ("scenario::SoundBinding", 5)] {
        let identities: Vec<_> = result.domain(domain).collect();
        assert_eq!(identities.len(), count, "{domain}: {}", result.source);
        assert!(identities.iter().all(|id| id.value == 255 && id.symbolic));
    }
}

#[test]
fn sound_control_names_require_the_original_slot_branch_and_keep_encoding() {
    let result = projections(PROGRAMS, "sound_controls", 12).render(Unspecified);
    result.count("scenario::SoundControl", 3);
    result.matching(3, |id| {
        id.domain == "effects::EffectId" && id.value == -1 && !id.symbolic
    });
    result.identity("scenario::SoundSlotOperation", 255, false);
}

#[test]
fn domain_metadata_resolves_selectors_catalogues_bitmasks_and_packed_titles() {
    let result = projections_with(PROGRAMS, "catalogues", 16, "use std::scenario;\n").render(Field);

    result.identity("characters::TitleId", 257, true);
}

#[test]
fn camera_track_commands_name_only_playback_options_and_command_specific_ids() {
    let mut body = String::from(
        "native::play_camera_track(s32(-1179648),u16(0),s16(1)); native::play_camera_track(1,-1,257); native::play_camera_track(1,memory::i32[0x810],native::random_mod(2));",
    );
    for command in 0..=14 {
        body.push_str(&format!(
            "result = native::configure_camera_track(u16({command}),1);"
        ));
    }
    body.push_str("result = native::configure_camera_track((4 + 1),u16(0)); result = native::configure_camera_track(5,255); result = native::configure_camera_track(11,999999); result = native::configure_camera_track(12,999999); result = native::configure_camera_track(memory::i32[0x814],1); result = native::configure_camera_track(15,native::random_mod(2)); result = 1;");

    let result = render_body(FieldScene(372), &body);
    command_names::<symphonia_constants::CameraTrackCommand>(
        &result.source,
        "scenario::CameraTrackCommand",
    );
    let compact = result.compact_source();
    assert_contains_all(
        &compact,
        &[
            "resource_handle: -1179648",
            "start_mode: u16(scenario::CameraTrackStart::Playing)",
            "repeat_mode: s16(scenario::CameraTrackRepeat::Loop)",
            "start_mode: -1, repeat_mode: 257",
            "start_mode: memory::i32[0x0810], repeat_mode: native::random_mod(",
            "encoded(scenario::CameraTrackCommand::SetRepeat, 4 + 1)",
            "value: u16(scenario::CameraTrackRepeat::Once)",
            "value: scenario::CameraTrackRepeat::Loop",
            "value: characters::CharacterId::Lloyd",
            "value: scenario::ActorSelector::Controlled",
            "scenario::CameraTrackCommand::SetTargetOffsetX, value: 999999",
            "operation: memory::i32[0x0814], value: 1",
            "operation: 15, value: native::random_mod(",
            "value: 255",
            "result = 1;",
        ],
    );
    result.count("scenario::CameraTrackCommand", 20);
    result.count("scenario::CameraTrackRepeat", 5);
    result.count("characters::CharacterId", 1);
}

#[test]
fn battle_camera_control_slots_and_relative_facing_keep_their_native_contexts() {
    let mut body = String::new();
    for command in 0..=11 {
        body.push_str(&format!(
            "result = native::configure_battle_camera(u16({command}),{command},0,0,0,0,0);"
        ));
    }
    body.push_str("result = native::configure_battle_camera((3 + 1),0,0,0,(-2147483648 | 60),0,0); result = native::configure_battle_camera(memory::i32[0x810],1,0,0,0,0,0); native::move_actor_relative(999999,90,s16(5),(-2147483648 | 20),u16(1)); native::move_actor_relative(1,0,1,1,0); native::move_actor_relative(123,0,1,1,2); result = native::configure_battle_control(s16(1),u16(2)); result = native::configure_battle_control(4,-1); result = native::configure_battle_control(0,8); result = 2;");

    let bytes = compile_body(&body);
    for context in [Battle, FieldScene(372)] {
        let result = render(context, &bytes);
        let compact = result.compact_source();
        assert_contains_all(
            &compact,
            &[
                "party_slot: s16(battle::BattleControlSlot::Slot1)",
                "mode: u16(battle::BattleControlMode::Auto)",
                "party_slot: battle::BattleControlSlot::Slot4, mode: battle::BattleControlMode::Query",
                "party_slot: 0, mode: 8",
                "heading_degrees: 90, distance: s16(5), speed_or_duration: -2147483648 | 20",
                "command: memory::i32[0x0810]",
                "result = 2;",
            ],
        );
        if context == Battle {
            command_names::<symphonia_constants::BattleCameraCommand>(
                &compact,
                "battle::BattleCameraCommand",
            );
            assert_contains_all(
                &compact,
                &[
                    "command: u16(0)",
                    "command: u16(1)",
                    "command: u16(11)",
                    "encoded(battle::BattleCameraCommand::MoveBy, 3 + 1)",
                    "actor_id: 999999",
                    "facing: u16(1)",
                    "actor_id: 1",
                ],
            );
            result.count("battle::BattleCameraCommand", 13);
            result.matching(0, |id| {
                matches!(
                    id.domain.as_str(),
                    "scenario::MovementFacing"
                        | "characters::CharacterId"
                        | "scenario::ActorSelector"
                )
            });
        } else {
            result.count("battle::BattleCameraCommand", 0);
            assert_contains_all(
                &compact,
                &[
                    "actor_id: scenario::ActorSelector::Controlled",
                    "facing: u16(scenario::MovementFacing::KeepHeading)",
                    "actor_id: characters::CharacterId::Lloyd",
                    "facing: scenario::MovementFacing::FollowMovement",
                    "facing: 2",
                ],
            );
            result.count("scenario::MovementFacing", 3);
        }
    }
}

#[test]
fn scene_model_names_apply_only_to_consumed_model_operands_in_the_matching_field() {
    let bytes = compile_body(
        r#"
        native::spawn_actor(500, -1179641, 0, 0, 0, s32(-1179641), 0, 0);
        native::create_scene_actor(501, 0, 0, 0, 0, (-1179640 - 1), 0, 0);
        native::spawn_interaction_actor(502, 0, 0, 0, 0, -1179640, 0, 0);
        native::spawn_collision_actor(503, 0, 0, 0, 0, -1179641, 0, 0);
        native::spawn_scenery_actor(504, 0, 0, 0, 0, -1179641, 0, 0);
        native::create_ring_station(505, 0, 0, 0, 0, -1179641);
        native::spawn_actor(-100, 0, 0, 0, 0, -1179641, 0, 0);
        native::spawn_actor(-1, 0, 0, 0, 0, -1179641, 0, 0);
        native::spawn_actor(999999, 0, 0, 0, 0, -1179641, 0, 0);
        native::configure_actor_animation(500, -1179641, 80, 0, 8);
        result = native::resolve_script_resource(-1179641);
    "#,
    );
    for field in [520, 521] {
        let domain = format!("resources::Field{field:04}ModelId");
        let small = format!("{domain}::SmallFish");
        let large = format!("{domain}::LargeFish");
        let result = render(FieldScene(field), &bytes).shows(&[
            "x: -1179641",
            &format!("resource_id: {small}"),
            &format!("encoded({small}, -1179640 - 1)"),
        ]);
        result.occurrences(&small, 5);
        result.occurrences(&large, 1);
        let identities = result.domain(&domain).collect::<Vec<_>>();
        assert_eq!(identities.len(), 6);
        assert!(identities.iter().all(|id| id.symbolic));
        // Emote/ignored branches, animation resources and a generic resolver
        // cannot acquire a model identity from an equal numeric value.
        assert!(identities.iter().all(|id| !matches!(
            id.native.as_str(),
            "configure_actor_animation" | "resolve_script_resource"
        )));
    }
    for context in [Unspecified, Field, World, Battle, Skit, FieldScene(518)] {
        render(context, &bytes).omits(&["ModelId::SmallFish", "ModelId::LargeFish"]);
    }
}
