use crate::*;

fn render_in(
    bytes: &[u8],
    contexts: [Context; 2],
    expected: &[&str],
    absent: &[&str],
) -> [Decompilation; 2] {
    contexts.map(|context| assert_rendering(bytes, context, expected, absent))
}

fn check_field_actor_selectors(source: &str) {
    assert_contains_all(
        source,
        &[
            "actor_id: scenario::ActorSelector::Controlled",
            "actor_id: scenario::ActorSelector::MainScenery",
            "actor_id: scenario::ActorSelector::SecondScenery",
            "actor_id: scenario::ActorSelector::ThirdScenery",
            "actor_id: scenario::ActorSelector::FourthScenery",
        ],
    );
}

fn command_names(source: &str, prefix: &str, names: impl Iterator<Item = &'static str>) {
    for name in names {
        let expected = format!("{prefix}::{name}");
        assert!(source.contains(&expected), "missing {expected} in {source}");
    }
}

#[test]
fn sealed_save_points_name_only_the_persisted_unlock_flag() {
    let body = "native::create_sealed_save_point(s16(850), u16(491), s32(73), u16(850));
        native::create_sealed_save_point(0, 0, 0, (849 + 1));
        native::create_sealed_save_point(0, 0, 0, 9999);
        result = 850;";

    let result = check_body(
        body,
        Context::Unspecified,
        &[
            "x: 850,",
            "y: u16(491),",
            "z: s32(73),",
            "unlock_flag: u16(story::StoryFlag::TrietRuins0220MemoryCircleUnlocked)",
            "encoded(story::StoryFlag::TrietRuins0220MemoryCircleUnlocked, 849 + 1)",
            "unlock_flag: 9999",
            "result = 850;",
        ],
        &[],
    );
    let flags = result
        .identities
        .iter()
        .filter(|id| id.native == "create_sealed_save_point")
        .collect::<Vec<_>>();
    assert_eq!(flags.len(), 3);
    assert!(
        flags
            .iter()
            .all(|id| { id.domain == "story::StoryFlag" && id.parameter == "unlock_flag" })
    );
    assert_eq!(
        flags
            .iter()
            .map(|id| (id.value, id.symbolic))
            .collect::<Vec<_>>(),
        [(850, true), (850, true), (9999, false)]
    );
}

#[test]
fn battle_music_distinguishes_automatic_encodings_from_tracks_and_stop_controls() {
    let mut body = String::new();
    for music in [
        "s16(-1)", "u16(0)", "s32(87)", "(86 + 1)", "-2", "32768", "65535", "30000",
    ] {
        body.push_str(&format!(
            "result = native::start_battle(4, 13, 0, {music}, 0, 0, 0, 0, 0, 0, 0, 0);"
        ));
    }
    body.push_str("result = -1; result = 0;");

    check_body(
        &body,
        Context::Unspecified,
        &[
            "music_id: s16(battle::BattleMusicSelection::Automatic)",
            "music_id: u16(battle::BattleMusicSelection::AutomaticEncodedZero)",
            "music_id: s32(music::MusicId::TheStruggleToSurvive)",
            "encoded(music::MusicId::TheStruggleToSurvive, 86 + 1)",
            "music_id: -2",
            "music_id: 32768",
            "music_id: 65535",
            "music_id: 30000",
            "result = -1;",
            "result = 0;",
        ],
        &["MusicControl::", "MusicId::Placeholder0"],
    );
}

#[test]
fn trigger_query_kinds_use_record_types_and_supplied_names() {
    let body = "result = native::trigger_exists(u16(1), 1302);
        result = native::trigger_exists(s32(2), 1302);
        result = native::trigger_exists(3, 1302);
        result = native::trigger_exists(0, 1302);
        result = native::trigger_exists(4, 1302); result = 3;";
    let bytes = compile_body(body);
    assert_rendering(
        &bytes,
        Context::Unspecified,
        &[
            "u16(scenario::TriggerKind::Touch)",
            "s32(scenario::TriggerKind::Automatic)",
            "kind: scenario::TriggerKind::Confirmed",
            "kind: 0",
            "kind: 4",
            "result = 3;",
        ],
        &["EventKind::"],
    );
    let mut modules = ModuleEdits::default();
    let custom =
        modules.replace_members("std::scenario", &[("Confirmed = 3,", "ModConfirmed = 3,")]);
    assert_rendering_with(
        &bytes,
        &custom,
        Context::Unspecified,
        &["scenario::TriggerKind::ModConfirmed"],
        &[],
    );
    let missing = modules.replace_members("std::scenario", &[("Touch = 1,", "")]);
    assert_rendering_with(
        &bytes,
        &missing,
        Context::Unspecified,
        &["kind: u16(1)"],
        &["EventKind::"],
    );
}

#[test]
fn dialogue_timer_and_yellow_flags_preserve_masks_widths_and_custom_definitions() {
    let body = "native::configure_dialogue(0, 1, -2, 4, 0, 0, 0, 0);
        native::configure_dialogue(0, u16(512), -2, 4, 0, 0, 0, 0);
        native::configure_dialogue(0, s32(513), -2, 4, 0, 0, 0, 0);
        native::configure_dialogue(0, s32(8704), -2, 4, 0, 0, 0, 0);
        result = 512;";
    let bytes = compile_body(body);
    let result = assert_rendering(
        &bytes,
        Context::Unspecified,
        &[
            "flags: scenario::DialogueFlag::TimedClose",
            "flags: u16(scenario::DialogueFlag::Yellow)",
            "s32(flags(scenario::DialogueFlag::TimedClose, scenario::DialogueFlag::Yellow))",
            "result = 512;",
        ],
        &[],
    );
    assert!(
        identities_in(&result, "scenario::DialogueFlag")
            .any(|id| id.value == 8704 && id.partial_mask)
    );
    assert!(
        result
            .source
            .contains("scenario::DialogueFlag::Yellow, 0x2000")
    );

    let mut modules = ModuleEdits::default();
    let custom = modules.replace_members(
        "std::scenario",
        &[
            ("TimedClose = 1,", "Mod0xTimer = 1,"),
            ("Yellow = 512,", "ModTint = 512,"),
        ],
    );
    let custom = assert_rendering_with(
        &bytes,
        &custom,
        Context::Unspecified,
        &[
            "scenario::DialogueFlag::Mod0xTimer",
            "scenario::DialogueFlag::ModTint",
        ],
        &[],
    );

    let masks: Vec<_> = identities_in(&custom, "scenario::DialogueFlag")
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

    let missing = modules.replace_members(
        "std::scenario",
        &[("Mod0xTimer = 1,", ""), ("ModTint = 512,", "")],
    );
    let result = assert_rendering_with(
        &bytes,
        &missing,
        Context::Unspecified,
        &[],
        &["Mod0xTimer", "ModTint"],
    );
    for value in [1, 512] {
        assert!(
            identities_in(&result, "scenario::DialogueFlag")
                .any(|id| id.value == value && !id.symbolic)
        );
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
    let result = assert_rendering(&bytes, Context::Unspecified, &[], &[]);
    for slot in 0..10 {
        let name = format!("scenario::ActorProperty::EmitterParameter{slot}");
        assert!(result.source.contains(&format!("u16({name})")));
        assert!(result.source.contains(&format!("s32({name})")));
    }
    assert!(
        result
            .source
            .contains("actor_id: 113, property: 123, value: 122")
    );
    assert!(result.source.contains("result = 113;"));
    assert_eq!(
        identities_in(&result, "scenario::ActorProperty")
            .filter(|id| id.symbolic)
            .count(),
        20
    );

    let mut modules = ModuleEdits::default();
    let custom = modules.replace_members(
        "std::scenario",
        &[("EmitterParameter2 = 115", "CustomEmitterSlot = 115")],
    );
    assert_rendering_with(
        &bytes,
        &custom,
        Context::Unspecified,
        &["scenario::ActorProperty::CustomEmitterSlot"],
        &["EmitterParameter2"],
    );

    let missing = modules.replace_members("std::scenario", &[("CustomEmitterSlot = 115,", "")]);
    assert_rendering_with(
        &bytes,
        &missing,
        Context::Unspecified,
        &["property: u16(115)"],
        &["CustomEmitterSlot"],
    );
}

#[test]
fn treasure_save_flags_and_gald_encoding_keep_item_and_story_domains_separate() {
    let text = source(
        "native::create_treasure_chest(22, 2, 0, 0, 0, 0, 0);
        native::create_treasure_chest(22, (1024 + 500), 0, 0, 0, 0, 0);
        native::create_treasure_chest(22, u16(1024), 0, 0, 0, 0, 0);
        result = native::is_treasure_opened(22); native::mark_treasure_opened(22);
        native::set_event_bit(22);",
    )
    .replace("use std::story;", "use std::story; use std::treasure;");
    let bytes = scenario::compile("loot", &text, definitions()).unwrap();
    let result = assert_rendering(
        &bytes,
        Context::Field,
        &[
            "treasure::TreasureFlag::TrietRuins0219LemonGel",
            "items::ItemId::LemonGel",
            "reward: treasure::TreasureRewardEncoding::GaldBase + 500",
            "u16(treasure::TreasureRewardEncoding::GaldBase)",
            "story::StoryFlag::RheairdsAvailable",
        ],
        &[],
    );
    assert!(
        identities_in(&result, "treasure::TreasureRewardEncoding")
            .any(|id| id.parameter == "reward_base")
    );
    assert!(!identities_in(&result, "items::ItemId").any(|id| id.value == 1024));
}

#[test]
fn ordinary_spawn_domains_follow_the_field_emote_and_battle_branches() {
    let bytes = compile_body(
        "native::spawn_actor(1, 0, 0, 0, s16(13), 1, u16(0), s32(-1));
        native::spawn_actor(-100, 0, 0, 0, 13, 999999, 0, native::random_mod(2));
        native::spawn_actor(999999, 0, 0, 0, 13, 363, 0, native::random_mod(2));",
    );
    let field = assert_rendering(
        &bytes,
        Context::Field,
        &[
            "actor_id: characters::CharacterId::Lloyd",
            "movement_kind: u16(scenario::ActorBehavior::Stationary)",
            "yaw: scenario::EmoteId::Hearts",
            "resource_id: scenario::ActorSelector::Controlled",
            "actor_id: 999999",
            "resource_id: 363",
            "speed_or_emote_duration: native::random_mod(",
        ],
        &[],
    );
    assert_eq!(field.identities.len(), 4);
    assert_eq!(field.source.matches("ActorSelector::Controlled").count(), 1);
    assert!(!field.source.contains("SorcerersRingStation"));

    let mut partial_sources = ModuleEdits::default();
    let module = partial_sources.edit("std::scenario");
    for domain in ["ActorBehavior", "EmoteId", "ActorSelector"] {
        module.replace_range(enum_declaration(module, domain), "");
    }
    let partial = partial_sources.definitions();
    for context in [Context::Battle, Context::Unspecified] {
        let result = assert_rendering_with(
            &bytes,
            &partial,
            context,
            &[
                "movement_kind: u16(0)",
                "yaw: s16(13)",
                "resource_id: 999999",
                "actor_id: 999999",
                "speed_or_emote_duration: native::random_mod(",
            ],
            &[],
        );
        assert!(
            result
                .identities
                .iter()
                .all(|id| id.domain == "characters::CharacterId")
        );
    }
    assert_diagnostic(
        scenario::decompile_with_context(&bytes, &partial, Context::Field),
        "missing std::scenario::ActorBehavior definitions",
    );
}

#[test]
fn model_node_queries_name_field_selectors_and_distinguish_names_from_body_parts() {
    let body = "result = native::find_actor_node(999996,u16(50));
        result = native::find_actor_node(999998,memory::i32[0x810]);
        result = native::find_actor_node(999997,0);
        result = native::find_actor_node(999980,2);
        result = native::find_actor_node(999999,52);
        native::set_actor_node_visibility(999996,52,1);
        native::set_actor_node_visibility(999999,-1,0);
        result = native::find_actor_body_part(999999,u16(2));
        result = native::find_actor_body_part(999996,(1 + 1));
        result = native::find_actor_body_part(2,56);
        result = native::find_actor_body_part(0,2);";

    let bytes = compile_body(body);
    for result in render_in(
        &bytes,
        [Context::Field, Context::FieldScene(373)],
        &[
            "name_index: u16(50)",
            "name_index: memory::i32[0x0810]",
            "name_index: 52",
            "actor_id: 999999, node_index: -1, visible: 0",
            "body_part: u16(scenario::BodyPartId::Spine1)",
            "encoded(scenario::BodyPartId::Spine1, 1 + 1)",
            "body_part: 56",
            "actor_id: characters::CharacterId::Colette",
        ],
        &[],
    ) {
        check_field_actor_selectors(&result.source);
        assert_eq!(result.identities.len(), 13);
        assert!(result.identities.iter().any(|id| {
            id.native == "set_actor_node_visibility"
                && id.parameter == "actor_id"
                && id.domain == "scenario::ActorSelector"
                && id.value == 999996
        }));
        assert!(
            result
                .identities
                .iter()
                .all(|id| id.parameter != "name_index")
        );
        assert_eq!(
            result.identities.iter().filter(|id| !id.symbolic).count(),
            1
        );
    }
    render_in(
        &bytes,
        [Context::Battle, Context::Unspecified],
        &[
            "actor_id: 999999",
            "body_part: scenario::BodyPartId::Spine1",
        ],
        &["scenario::ActorSelector"],
    );
}

#[test]
fn attachment_queries_name_field_actors_and_preserve_battle_ignored_operands() {
    let body = "native::read_actor_attachment(999999,84);
        native::read_actor_attachment(999996,1);
        native::read_actor_attachment(999997,0);
        native::read_actor_attachment(999998,memory::i32[0x810]);
        native::read_actor_attachment(999980,84);
        native::read_actor_attachment((1 + 0),84);
        native::read_actor_attachment(5,0);
        native::read_actor_attachment(1,-1);
        native::read_actor_attachment(999999,-1);";

    let bytes = compile_body(body);
    for result in render_in(
        &bytes,
        [Context::Field, Context::FieldScene(511)],
        &[
            "encoded(characters::CharacterId::Lloyd, 1 + 0)",
            "actor_id: characters::CharacterId::Sheena",
            "bone_index: 84",
            "bone_index: memory::i32[0x0810]",
            "actor_id: 1, bone_index: -1",
            "actor_id: 999999, bone_index: -1",
        ],
        &[],
    ) {
        check_field_actor_selectors(&result.source);
        assert_eq!(result.identities.len(), 7);
        assert!(
            result
                .identities
                .iter()
                .all(|id| id.parameter == "actor_id" && id.symbolic)
        );
    }
    for result in render_in(
        &bytes,
        [Context::Battle, Context::Unspecified],
        &["actor_id: 999999, bone_index: 84"],
        &[],
    ) {
        assert!(result.identities.is_empty(), "{}", result.source);
    }
}

#[test]
fn bone_rotation_and_scale_signatures_distinguish_axes_slots_and_duration() {
    let body = "native::configure_actor_bone_rotation(999999,u16(2),84,s32(10),u16(20),s16(30));
        native::configure_actor_attachment(999996,(1 + 1),memory::i32[0x810],10,20,30,0);
        native::configure_actor_bone_scale(999998,7,84,-100,0,200,0);
        native::configure_actor_bone_rotation(1,99,-1,native::random_mod(2),0,0);
        native::configure_actor_attachment(999999,99,-1,0,0,0,-1);
        native::configure_actor_bone_scale(1,99,-1,0,0,0,-1);
        native::configure_actor_attachment(4,8,84,0,0,0,1);";

    let bytes = compile_body(body);
    for result in render_in(
        &bytes,
        [Context::Field, Context::FieldScene(511)],
        &[
            "actor_id: scenario::ActorSelector::Controlled",
            "actor_id: scenario::ActorSelector::MainScenery",
            "actor_id: scenario::ActorSelector::ThirdScenery",
            "controller_slot: u16(scenario::BoneControllerSlot::Slot2)",
            "encoded(scenario::BoneControllerSlot::Slot2, 1 + 1)",
            "controller_slot: scenario::BoneControllerSlot::Slot7",
            "rotation_x: s32(10)",
            "rotation_z: u16(20)",
            "rotation_y: s16(30)",
            "duration: 0",
            "bone_index: 84",
            "bone_index: memory::i32[0x0810]",
            "scale_x_percent: -100",
            "scale_y_percent: 0",
            "scale_z_percent: 200",
            "actor_id: 1",
            "bone_index: -1",
            "rotation_x: native::random_mod(",
            "controller_slot: 99",
            "duration: -1",
            "controller_slot: 8",
            "actor_id: characters::CharacterId::Raine",
        ],
        &[],
    ) {
        assert!(
            !result
                .identities
                .iter()
                .any(|id| id.parameter == "bone_index")
        );
        assert_eq!(result.identities.len(), 8);
        assert_eq!(
            result.identities.iter().filter(|id| !id.symbolic).count(),
            1
        );
    }
    render_in(
        &bytes,
        [Context::Battle, Context::Unspecified],
        &["actor_id: 999999"],
        &["scenario::ActorSelector"],
    );
}

#[test]
fn session_commands_type_only_consumed_toggle_values_and_keep_ignored_expressions() {
    let mut body = String::new();
    for command in [3, 4, 5, 12, 15] {
        for value in [-1, 0, 1, 2, 65535] {
            body.push_str(&format!(
                "result = native::configure_session({command},{value});\n"
            ));
        }
    }
    for command in [10, 11, 13, 14, 16, 18] {
        body.push_str(&format!(
            "result = native::configure_session({command},0);\n"
        ));
    }
    body.push_str("result = native::configure_session(9,-1); result = native::configure_session(memory::i32[0x810],-1); result = native::configure_session(11,native::random_mod(2)); result = native::configure_session((3 + 9),u16(1));");

    let bytes = compile_body(&body);
    for context in [Context::Field, Context::Unspecified] {
        let result = assert_rendering(&bytes, context, &[], &[]);
        command_names(
            &result.source,
            "command: scenario::SessionCommand",
            symphonia_constants::SessionCommand::ALL
                .iter()
                .map(|command| command.name()),
        );
        assert_contains_all(
            &result.source,
            &[
                "value: scenario::SessionToggle::Query",
                "value: scenario::SessionToggle::Disabled",
                "value: scenario::SessionToggle::Enabled",
                "value: 2",
                "value: 65535",
                "command: 9, value: -1",
                "command: memory::i32[0x0810], value: -1",
                "command: scenario::SessionCommand::GameClearCount, value: 0",
                "value: native::random_mod(",
                "encoded(scenario::SessionCommand::LeaderLocked, 3 + 9)",
                "value: u16(scenario::SessionToggle::Enabled)",
            ],
        );
        assert_eq!(result.identities.len(), 60);
        assert_eq!(
            identities_in(&result, "scenario::SessionToggle").count(),
            26
        );
        assert_eq!(
            result.identities.iter().filter(|id| !id.symbolic).count(),
            11
        );
    }
}

#[test]
fn scenery_animation_domains_follow_each_handlers_layer_routing() {
    let body = "native::configure_scenery_animation(999980, s16(-1), u16(178), 0, -100, (2 | 8));
        native::configure_scenery_animation(999997, 0, (177 + 1), 1, 100, 1);
        native::configure_scenery_animation(4, 3, -1179648, 0, 0, 0);
        native::configure_scenery_animation(0, 4, 60000, 0, 100, 64);
        native::configure_scenery_animation(999996, 2, -1179648, 0, 100, s32(65544));
        native::clear_scenery_animation(999980, -1);
        native::seek_scenery_animation(999997, 0, 178);
        native::set_scenery_animation_rate(999998, 1, -100);
        native::clear_scenery_animation(4, 2);
        native::clear_scenery_animation(2, 3);
        native::seek_scenery_animation(3, -1, 10);
        native::set_scenery_animation_rate(999996, 0, 100);";

    let bytes = compile_body(body);
    for result in render_in(
        &bytes,
        [Context::Field, Context::FieldScene(520)],
        &[
            "layer: scenario::SceneryLayer::FourthActor",
            "layer: scenario::SceneryLayer::SecondActor",
            "layer: scenario::SceneryLayer::Fourth",
            "layer: scenario::SceneryLayer::Default",
            "channel: s16(scenario::SceneryAnimationChannel::Base)",
            "channel: scenario::SceneryAnimationChannel::Slot3",
            "resource_id: u16(resources::FieldAnimationId::UnassignedMotion178)",
            "encoded(resources::FieldAnimationId::UnassignedMotion178, 177 + 1)",
            "flags: scenario::AnimationFlag::Paused | scenario::AnimationFlag::Once",
            "flags: scenario::AnimationFlag::Default",
            "flags: scenario::AnimationFlag::None",
            "flags: flags(scenario::AnimationFlag::Once, 0x10000)",
            "layer: 999980",
            "layer: 999997",
            "layer: 999998",
            "layer: 4",
            "layer: scenario::SceneryLayer::Second",
            "layer: scenario::SceneryLayer::Third",
            "layer: scenario::SceneryLayer::MainActor",
            "resource_id: -1179648",
            "resource_id: 60000",
            "channel: 4",
            "flags: 64",
            "frame: 178",
        ],
        &[],
    ) {
        assert!(
            !result
                .identities
                .iter()
                .any(|id| id.native != "configure_scenery_animation"
                    && id.parameter == "layer"
                    && matches!(id.value, 4 | 999980 | 999997 | 999998))
        );
        assert_eq!(
            identities_in(&result, "resources::FieldAnimationId").count(),
            3
        );
    }
    render_in(
        &bytes,
        [Context::Battle, Context::Unspecified],
        &["scenario::AnimationFlag::Once"],
        &["resources::FieldAnimationId"],
    );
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
        let selected = modules.definitions();
        let result = assert_rendering_with(&bytes, &selected, Context::Field, &[], &[]);
        if let Some(name) = expected {
            assert!(result.source.contains(name));
        } else {
            assert!(!result.source.contains("BuiltinFieldModelId"));
        }
        assert!(result.source.contains("resource_id: 25"));
    }
    let scene_enum = "\npub enum Field0373ModelId { CustomMarker = 24, }\n";
    let marker = "resources::Field0373ModelId::CustomMarker";
    let mut modules = ModuleEdits::default();
    let resources = modules.edit("std::resources");
    resources.replace_range(enum_declaration(resources, "BuiltinFieldModelId"), "");
    let legacy = modules.definitions();
    assert_rendering_with(
        &bytes,
        &legacy,
        Context::Field,
        &[],
        &["BuiltinFieldModelId"],
    );

    modules.edit("std::resources").push_str(scene_enum);
    let scoped = modules.definitions();
    assert_rendering_with(&bytes, &scoped, Context::FieldScene(372), &[], &[marker]);
    assert_rendering_with(&bytes, &scoped, Context::FieldScene(373), &[marker], &[]);

    // A scene definition also takes precedence when the built-in enum exists.
    let mut modules = ModuleEdits::default();
    modules.edit("std::resources").push_str(scene_enum);
    let scoped = modules.definitions();
    assert_rendering_with(
        &bytes,
        &scoped,
        Context::FieldScene(373),
        &[marker],
        &["BuiltinFieldModelId"],
    );
}

#[test]
fn ring_station_source_names_only_the_model_and_keeps_the_skipped_expression() {
    let bytes = compile_body(
        "native::create_ring_station(999999, u16(363), s32(13), s16(-1), 13, u16(363));
        native::create_ring_station(4, 0, 0, 363, (10 + 3), (360 + 3));
        native::create_ring_station(100, 0, 0, 0, native::random_mod(2), memory::i32[0x810]);
        native::create_ring_station(100, 0, 0, 0, 13, 60000);
        native::create_ring_station(100, 0, 0, 0, 13, 24);
        native::create_ring_station(100, 0, 0, 0, 13, -1);",
    );
    for result in render_in(
        &bytes,
        [Context::Field, Context::FieldScene(412)],
        &[
            "actor_id: 999999",
            "actor_id: 4",
            "x: u16(363)",
            "y: s32(13)",
            "z: s16(-1)",
            "unused_4: 13",
            "unused_4: 10 + 3",
            "unused_4: native::random_mod(",
            "resource_id: u16(resources::FieldModelId::SorcerersRingStation)",
            "encoded(resources::FieldModelId::SorcerersRingStation, 360 + 3)",
            "resource_id: memory::i32[0x0810]",
            "resource_id: 60000",
            "resource_id: resources::BuiltinFieldModelId::Sphere",
            "resource_id: -1",
        ],
        &[],
    ) {
        assert_eq!(result.identities.len(), 4);
        assert!(
            result
                .identities
                .iter()
                .all(|id| id.native == "create_ring_station"
                    && id.parameter == "resource_id"
                    && matches!(
                        id.domain.as_str(),
                        "resources::FieldModelId" | "resources::BuiltinFieldModelId"
                    ))
        );
        assert_eq!(
            result
                .identities
                .iter()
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
        let error = scenario::compile("void-call", &source(body), definitions()).unwrap_err();
        assert!(
            error.to_string().contains("does not return a value"),
            "{error}"
        );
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
        let error = scenario::compile("bad-sound-label", &source(body), definitions())
            .unwrap_err()
            .to_string();
        assert!(error.contains("unexpected parameter"), "{body}\n{error}");
    }
}

#[test]
fn location_caption_overlay_key_is_named_only_at_its_field_constructor() {
    let bytes = compile_body(
        "native::create_overlay(999989, -1179648, 320, 240, -1, -1, 0, 255, 255, 255, 255, 1, (25 * 8 + 15)); native::create_overlay((1000000 - 11), -1179647, 320, 240, -1, -1, 0, 255, 255, 255, 255, 1, 240); native::create_overlay(123, -1179648, 320, 240, -1, -1, 0, 255, 255, 255, 255, 1, 999989); native::despawn_actor(999989); result = 999989;",
    );
    for context in [
        Context::Field,
        Context::FieldScene(29),
        Context::Battle,
        Context::World,
        Context::Skit,
        Context::Unspecified,
    ] {
        let result = assert_rendering(&bytes, context, &[], &[]);
        let named = matches!(context, Context::Field | Context::FieldScene(_));
        assert_eq!(
            result
                .source
                .matches("scenario::OverlayActorId::LocationCaption")
                .count(),
            if named { 2 } else { 0 }
        );
        if named {
            assert!(
                result
                    .source
                    .contains("encoded(scenario::OverlayActorId::LocationCaption, 1000000 - 11)")
            );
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
    let mut body = String::new();
    for flags in [
        "u16(8)", "s32(60)", "s16(16)", "20", "(4 + 16)", "1", "0", "-1",
    ] {
        body.push_str(&format!(
            "native::configure_actor_animation(1, 0, 0, 0, {flags});"
        ));
    }
    body.push_str(
        "native::configure_actor_animation(1, 0, 0, 0, (memory::i32[0x0814] += 1));
        native::configure_actor_animation(1, -1, 12, 0, 8);
        native::configure_actor_animation(1, memory::i32[0x0810], 12, 0, 8);",
    );

    let bytes = compile_body(&body);
    for context in [
        Context::Field,
        Context::FieldScene(13),
        Context::World,
        Context::Skit,
        Context::Unspecified,
    ] {
        let result = assert_rendering(&bytes, context, &[], &[]);
        assert_eq!(identities_in(&result, "scenario::AnimationFlag").count(), 2);
        assert_eq!(result.source.matches("AnimationFlag::Once").count(), 2);
        assert_contains_all(
            &result.source,
            &[
                "flags: u16(8)",
                "flags: s32(60)",
                "flags: s16(16)",
                "flags: 20",
                "flags: 4 + 16",
                "flags: 1",
                "flags: 0",
                "flags: -1",
                "flags: memory::i32[0x0814] += 1",
            ],
        );
        assert_eq!(
            result.source.contains("AnimationSource::Automatic"),
            context != Context::Unspecified
        );
    }
    // Battle resource0 resolves a resource directly. Its flags are consumed.
    let battle = assert_rendering(&bytes, Context::Battle, &[], &[]);
    assert_eq!(
        identities_in(&battle, "scenario::AnimationFlag").count(),
        10
    );
    assert!(
        battle
            .source
            .contains("flags: u16(scenario::AnimationFlag::Once)")
    );
    assert!(!battle.source.contains("AnimationSource::Automatic"));
}

#[test]
fn model_animation_slots_require_the_current_model_selector() {
    let body = "native::configure_actor_animation(1, -1, u16(12), 0, 8);
        native::configure_actor_animation(1, -1, s16(0), 0, 8);
        native::configure_actor_animation(1, -1, (8 + 4), 0, 8);
        native::configure_actor_animation(1, 65536, u16(12), 0, 8);
        native::configure_actor_animation(1, memory::i32[0x0810], s32(12), 0, 8);
        native::configure_actor_animation(1, 0, s16(12), 0, 8);
        native::configure_actor_animation(1, -2, 12, 0, 8);";

    let bytes = compile_body(body);
    for (context, count) in [
        (Context::Field, 3),
        (Context::FieldScene(13), 3),
        (Context::Battle, 0),
        (Context::World, 0),
        (Context::Skit, 0),
        (Context::Unspecified, 0),
    ] {
        let result = assert_rendering(&bytes, context, &[], &[]);
        assert_eq!(
            identities_in(&result, "scenario::AnimationSlot").count(),
            count
        );
        assert_eq!(
            result.source.contains("AnimationSource::Automatic"),
            !matches!(context, Context::Battle | Context::Unspecified)
        );
        if count != 0 {
            assert_contains_all(
                &result.source,
                &[
                    "resource_index: u16(scenario::AnimationSlot::Idle)",
                    "resource_index: s16(scenario::AnimationSlot::Default)",
                    "encoded(scenario::AnimationSlot::Idle, 8 + 4)",
                    "resource_index: u16(12)",
                    "resource_index: s32(12)",
                    "resource_index: s16(12)",
                    "resource_index: 12",
                ],
            );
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

    let result = check_body(
        &body,
        Context::Field,
        &[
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
        ],
        &[
            "characters::CharacterId::Raine",
            "character: scenario::ActorSelector::Controlled",
            "skill: scenario::ExGemUpdate",
            "skill: characters::ExSkillId",
        ],
    );
    assert!(!result.identities.iter().any(|id| id.value == 201));
    assert!(
        !result
            .identities
            .iter()
            .any(|id| id.native == "configure_dialogue"
                && id.parameter == "actor_id"
                && id.domain != "scenario::DialogueGrid")
    );
    assert_eq!(
        identities_in(&result, "scenario::AnimationSlot")
            .filter(|id| id.value == 0)
            .count(),
        1
    );
}

#[test]
fn world_transfers_name_landmarks_without_retyping_field_coordinates() {
    let result = check_body(
        "native::change_field(3000, s32(2), 0, 0, 2);
        native::change_field((3000 + 1), (260 + 7), 0, 0, 2);
        native::change_field(5, 2, 0, 0, 2);
        native::change_field(memory::i32[0x0810], 2, 0, 0, 2);
        native::play_world_cinematic(514, 3000, 19, 0, 0, 2);
        native::play_world_cinematic(514, 5, 19, 0, 0, 2);
        native::play_world_cinematic(514, memory::i32[0x0810], 19, 0, 0, 2);",
        Context::Unspecified,
        &[
            "scenario::WorldTransferId::Standard",
            "encoded(scenario::WorldTransferId::Alternate, 3000 + 1)",
        ],
        &[],
    );
    assert_eq!(
        identities_in(&result, "scenario::WorldTransferId")
            .map(|id| (id.native.as_str(), id.value, id.symbolic))
            .collect::<Vec<_>>(),
        [
            ("change_field", 3000, true),
            ("change_field", 3001, true),
            ("play_world_cinematic", 3000, true)
        ]
    );
    assert!(
        result
            .source
            .contains("s32(locations::WorldLocationId::Iselia)")
    );
    assert!(
        result
            .source
            .contains("encoded(locations::WorldLocationId::FoojiMountains, 260 + 7)")
    );
    assert!(
        result
            .source
            .contains("locations::WorldLocationId::ThodaGeyser")
    );
    let landmarks: Vec<_> = identities_in(&result, "locations::WorldLocationId")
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
    let bytes = compile_body(
        "result = native::resolve_script_resource(s32(68611));
        result = native::resolve_script_resource((68600 + 14));
        native::configure_actor_animation(1, 68611, 12, 10, 0);
        result = native::resolve_script_resource(68612);
        result = 68611;",
    );
    let mut sources = ModuleEdits::default();
    let renamed = sources.replace_members(
        "std::resources",
        &[("RadialBurst = 68611", "RadialBurstForMod = 68611")],
    );
    let result = assert_rendering_with(
        &bytes,
        &renamed,
        Context::Field,
        &[
            "packed_resource: resources::FieldOverlayId::RadialBurstForMod",
            "encoded(resources::FieldOverlayId::OrnateRing, 68600 + 14)",
            "resource_id: 68611",
            "result = 68611;",
        ],
        &[],
    );
    assert_eq!(
        identities_in(&result, "resources::FieldOverlayId").count(),
        2
    );
    assert!(
        identities_in(&result, "resources::FieldModelId")
            .any(|id| id.native == "configure_actor_animation"
                && id.value == 68611
                && !id.symbolic)
    );

    let moved = sources.replace_members(
        "std::resources",
        &[("RadialBurstForMod = 68611", "RadialBurstForMod = 68612")],
    );
    let result = assert_rendering_with(&bytes, &moved, Context::Field, &[], &[]);
    assert!(
        identities_in(&result, "resources::FieldOverlayId")
            .any(|id| id.value == 68611 && !id.symbolic)
    );
    assert!(
        result
            .source
            .contains("packed_resource: resources::FieldOverlayId::RadialBurstForMod")
    );

    let resources = sources.edit("std::resources");
    resources.replace_range(enum_declaration(resources, "FieldOverlayId"), "");
    let partial = sources.definitions();
    assert_diagnostic(
        scenario::decompile_with_context(&bytes, &partial, Context::Field),
        "missing std::resources::FieldOverlayId definitions",
    );
}

#[test]
fn sound_default_selectors_follow_consuming_branches_and_preserve_encoding() {
    let result = check_body(
        "native::play_sound(30, s16(255), u16(255), s32(255));
        native::play_sound(-1, 0, 255, 0);
        native::play_sound(-1, 0, 255, 255);
        native::play_sound(memory::i32[0x0810], 0, 255, 4);
        native::play_sound(30, 0, (250 + 5), (250 + 5));
        native::play_sound(30, 0, -1, 65535);
        native::play_sound(30, 0, 511, 511);
        native::play_sound(30, 0, 200, 4);
        native::play_sound(30, 0, -80, 255);
        native::play_sound(30, 0, 255, memory::i32[0x0810]);
        native::play_sound(memory::i32[0x0810], 0, 255, 255);
        native::play_sound_simple(30, 255);
        native::configure_sound(255, 100, s16(255));
        native::configure_sound(0, 101, 255);
        native::configure_sound(0, 102, 255);
        native::configure_sound(0, 255, 255);
        native::configure_sound(0, memory::i32[0x0810], 255);
        result = 255;",
        Context::Unspecified,
        &[],
        &[],
    );
    let compact = result
        .source
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    assert_contains_all(
        &compact,
        &[
            "pan_offset: 255",
            "volume: u16(scenario::SoundVolume::FieldDefault)",
            "binding_index: s32(scenario::SoundBinding::Unbound)",
            "encoded(scenario::SoundVolume::FieldDefault, 250 + 5)",
            "encoded(scenario::SoundBinding::Unbound, 250 + 5)",
            "volume: -1, binding_index: 65535",
            "volume: 511, binding_index: 511",
            "volume: 200, binding_index: 4",
            "volume: -80, binding_index: scenario::SoundBinding::Unbound",
            "binding_index: 255, operation: scenario::SoundSlotOperation::Volume, value: scenario::SoundVolume::FieldDefault",
            "operation: scenario::SoundSlotOperation::Pan, value: 255",
            "operation: scenario::SoundSlotOperation::Stop, value: 255",
            "operation: 255, value: 255",
            "result = 255;",
        ],
    );
    for (domain, count) in [("scenario::SoundVolume", 6), ("scenario::SoundBinding", 5)] {
        let identities: Vec<_> = identities_in(&result, domain).collect();
        assert_eq!(identities.len(), count, "{domain}: {}", result.source);
        assert!(identities.iter().all(|id| id.value == 255 && id.symbolic));
    }
}

#[test]
fn sound_control_names_require_the_original_slot_branch_and_keep_encoding() {
    let result = check_body(
        "native::play_sound(-1, 0, 255, 0);
        native::play_sound(s16(-1), 0, 255, 4);
        native::play_sound((0 - 1), 0, 255, (1 + 2));
        native::play_sound(-1, 0, 255, 255);
        native::play_sound(-1, 0, 255, memory::i32[0x0810]);
        native::play_sound_simple(-1, 0);
        native::audio_command(-1);
        native::configure_sound(0, s16(100), 75);
        native::configure_sound(0, 101, 0);
        native::configure_sound(4, (100 + 2), 0);
        native::configure_sound(0, 255, 0);
        result = -1;",
        Context::Unspecified,
        &[
            "s16(scenario::SoundControl::StopSlot)",
            "encoded(scenario::SoundControl::StopSlot, 0 - 1)",
            "scenario::MusicControl::Stop",
            "s16(scenario::SoundSlotOperation::Volume)",
            "scenario::SoundSlotOperation::Pan",
            "encoded(scenario::SoundSlotOperation::Stop, 100 + 2)",
            "operation: 255",
            "result = -1;",
        ],
        &[],
    );
    assert_eq!(identities_in(&result, "scenario::SoundControl").count(), 3);
    assert_eq!(
        identities_in(&result, "effects::EffectId")
            .filter(|id| id.value == -1 && !id.symbolic)
            .count(),
        3
    );
    assert!(
        identities_in(&result, "scenario::SoundSlotOperation")
            .any(|id| id.value == 255 && !id.symbolic)
    );
}

#[test]
fn domain_metadata_resolves_selectors_catalogues_bitmasks_and_packed_titles() {
    let text = source("native::yield_command(0, 1);
        result = native::set_actor_property(999999, 10, 1);
        result = native::set_camera_property(10, 20);
        native::set_camera_orbit(330,0,270,1510);
        native::set_camera_target_actor(999999);
        native::set_camera_target_offset(0,0,87);
        native::camera_path_command(19,999999,0,0,87,0);
        native::camera_path_command(14,999999,0,0,1,0);
        native::configure_dialogue(0, s16(flags(scenario::DialogueFlag::AutoSide, scenario::DialogueFlag::Persistent)), -1, 1, 0, 0, u16(4), u16(5));
        native::learn_title(257); native::learn_technique(1, 1);
        native::learn_recipe(0); native::configure_ex_gem(1, 0, 1, 1);
        result = native::set_equipped_title(2, 257);
        result = native::load_portrait(851968);
        native::set_portrait_talking(1, 714523);")
        .replace("use std::story;", "use std::story; use std::scenario;");
    let bytes = scenario::compile("typed", &text, definitions()).unwrap();
    let result = assert_rendering(
        &bytes,
        Context::Field,
        &[
            "scenario::WaitCondition::Ticks",
            "scenario::ActorSelector::Controlled",
            "scenario::ActorProperty::DisableGrounding",
            "scenario::CameraProperty::PositionMinY",
            "x_degrees: 330",
            "distance: 1510",
            "scenario::CameraPathCommand::ReadAnglesToActor",
            "x_or_value: scenario::ActorSelector::Controlled",
            "timing_or_offset_z: 87",
            "x_or_value: 999999",
            "characters::TitleId::ColetteFledglingChosen",
            "techniques::TechniqueId::DemonFangLloyd",
            "recipes::RecipeId::Sandwich",
            "characters::ExSkillId::Strong",
            "skits::PortraitId::LloydNeutral",
            "skits::PortraitTalkMode::Exclusive",
            "flags(scenario::DialogueFlag::Persistent, scenario::DialogueFlag::AutoSide)",
        ],
        &[],
    );

    assert!(identities_in(&result, "characters::TitleId").any(|id| id.value == 257 && id.symbolic));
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

    let result = check_body(&body, Context::FieldScene(372), &[], &[]);
    command_names(
        &result.source,
        "scenario::CameraTrackCommand",
        symphonia_constants::CameraTrackCommand::ALL
            .iter()
            .map(|command| command.name()),
    );
    let compact = result
        .source
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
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
    assert_eq!(
        identities_in(&result, "scenario::CameraTrackCommand").count(),
        20
    );
    assert_eq!(
        identities_in(&result, "scenario::CameraTrackRepeat").count(),
        5
    );
    assert_eq!(identities_in(&result, "characters::CharacterId").count(), 1);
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
    for context in [Context::Battle, Context::FieldScene(372)] {
        let result = assert_rendering(&bytes, context, &[], &[]);
        let compact = result
            .source
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ");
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
        if context == Context::Battle {
            command_names(
                &compact,
                "battle::BattleCameraCommand",
                symphonia_constants::BattleCameraCommand::ALL
                    .iter()
                    .map(|command| command.name()),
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
            assert_eq!(
                identities_in(&result, "battle::BattleCameraCommand").count(),
                13
            );
            assert!(!result.identities.iter().any(|id| matches!(
                id.domain.as_str(),
                "scenario::MovementFacing" | "characters::CharacterId" | "scenario::ActorSelector"
            )));
        } else {
            assert!(
                !result
                    .identities
                    .iter()
                    .any(|id| id.domain == "battle::BattleCameraCommand")
            );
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
            assert_eq!(
                identities_in(&result, "scenario::MovementFacing").count(),
                3
            );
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
        let result = assert_rendering(
            &bytes,
            Context::FieldScene(field),
            &[
                "x: -1179641",
                &format!("resource_id: {small}"),
                &format!("encoded({small}, -1179640 - 1)"),
            ],
            &[],
        );
        assert_eq!(
            result.source.matches(&small).count(),
            5,
            "{}",
            result.source
        );
        assert_eq!(result.source.matches(&large).count(), 1);
        let identities = identities_in(&result, &domain).collect::<Vec<_>>();
        assert_eq!(identities.len(), 6);
        assert!(identities.iter().all(|id| id.symbolic));
        // Emote/ignored branches, animation resources and a generic resolver
        // cannot acquire a model identity from an equal numeric value.
        assert!(identities.iter().all(|id| !matches!(
            id.native.as_str(),
            "configure_actor_animation" | "resolve_script_resource"
        )));
    }
    for context in [
        Context::Unspecified,
        Context::Field,
        Context::World,
        Context::Battle,
        Context::Skit,
        Context::FieldScene(518),
    ] {
        assert_rendering(
            &bytes,
            context,
            &[],
            &["ModelId::SmallFish", "ModelId::LargeFish"],
        );
    }
}
