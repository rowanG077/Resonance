//! Typed IDs for the GQSEAF native-call ABI. Interpreter control-flow opcodes
//! are separate. Numbered variants identify catalogued calls whose meaning is
//! unresolved; having an ID does not imply that a runtime handler is registered.

use crate::semantics::NativeProcedure;

// Keep each opcode beside its signature. An omitted parameter type is
// an unaudited word. The derive rejects mixed typed and untyped parameters.
macro_rules! procedures {
    ($(
        $(#[$doc:meta])*
        $opcode:literal $([$($flags:tt)*])?
        $name:ident($($(#[$attr:meta])* $arg:ident $(: $ty:ident $(:: $path:ident)*)?),* $(,)?)
        $(-> $result:tt $(:: $ret:ident)*)?;
    )*) => {
        #[asset_schema_derive::native_abi]
        trait Gqseaf {
            $(
                $(#[$doc])*
                #[native(opcode = $opcode $(, $($flags)*)?)]
                fn $name($($(#[$attr])* $arg: word!($($ty $(:: $path)*)?)),*) $(-> $result $(:: $ret)*)?;
            )*
        }
    };
}

// An actor slot uses scene-dependent selectors. An optional family, as in
// `#[actor("character")]`, also accepts assets. Portrait slots are numeric.
// Signatures name the public script call and its arguments. An underscore marks
// an unaudited return type. A missing return annotation means void unless the
// return behavior is unknown. Missing writes are unknown; an empty list is audited.
procedures! {
    /// The first four opcodes are dispatched by the interpreter.
    0x01 [control_flow] jump();
    0x02 [control_flow] call();
    0x03 [control_flow] r#return();
    0x04 [control_flow] branch_false();
    0x0a close_dialogue(slot: scenario::DialogueSlot);
    0x0b [unknown_return] expand_message(message);
    0x0c configure_dialogue(
        slot: scenario::DialogueSlot, flags: scenario::DialogueFlag,
        attachment: scenario::DialogueAnchor,
        #[actor("character")] actor_id: i32,
        x: i32, y: i32, primary_message: i32, secondary_message: i32,
    );
    0x0d get_dialogue_status(slot: scenario::DialogueSlot) -> scenario::DialogueStatus;
    0x0e create_save_point(x, y, z, reserved);
    0x0f start_enemy_battle(
        #[actor("character")] actor_id: i32,
        defeat_policy: battle::BattleDefeatPolicy,
    ) -> battle::BattleOutcome;

    0x10 spawn_actor(
        #[actor("character")] actor_id,
        x, y, z, yaw, #[asset("field_model")] #[asset("character")] resource_id, movement_kind,
        speed_or_emote_duration,
    );
    0x11 [unknown_return] discard_14_arguments(
        arg0, arg1, arg2, arg3, arg4, arg5, arg6, arg7, arg8, arg9, arg10, arg11, arg12, arg13,
    );
    0x12 [writes = []] despawn_actor(#[actor("character")] actor_id);
    0x13 get_actor_heading(#[actor("character")] actor_id) -> _;
    0x14 set_actor_heading(#[actor("character")] actor_id, value);
    0x15 is_actor_moving(#[actor("character")] actor_id) -> _;
    0x16 [writes = []] move_actor(#[actor("character")] actor_id, x, y, z, speed_or_duration);
    0x17 [unknown_return] native_17(arg0, arg1);
    0x18 move_actor_relative(
        #[actor("character")] actor_id, heading_degrees, distance, speed_or_duration,
        facing,
    );
    0x19 [writes = []] set_actor_position(#[actor("character")] actor_id, x, y, z);
    0x1a face_actor_after_movement(#[actor("character")] actor_id, heading_degrees);
    0x1b despawn_actor_after_movement(#[actor("character")] actor_id);
    0x1c [writes = []] get_actor_property(
        #[actor("character")] actor_id: i32,
        property: scenario::ActorProperty,
    ) -> _;
    0x1d [writes = []] set_actor_property(
        #[actor("character")] actor_id: i32,
        property: scenario::ActorProperty,
        #[asset("encounter-pool")] #[asset("arena")] value: i32,
    ) -> _;
    0x1e set_actor_path_point(#[actor("character")] actor_id, point, x, y, z, reverse);
    0x1f spawn_enemy_actor(
        #[actor("character")] actor_id, #[asset("encounter-pool")] encounter_pool_id,
        #[asset("arena")] arena_id,
        x, y, z, yaw, normal_speed, alert_speed, event_key,
        #[asset("field_model")] resource_id, behavior, random_turns, alert_response, radius,
        unused,
    );

    0x20 [writes = []] change_item_count(#[asset("item")] item_id: items::ItemId, amount: i32) -> _;
    0x21 get_item_count(#[asset("item")] item_id: items::ItemId) -> _;
    0x22 select_party_member(
        #[asset("character")] member_or_mode: characters::CharacterId,
    ) -> characters::CharacterId;
    0x23 set_player_model(#[asset("field_model")] resource);
    0x24 add_party_member(#[asset("character")] input_value: characters::CharacterId) -> _;
    0x25 remove_party_member(#[asset("character")] character_id: characters::CharacterId) -> _;
    0x26 replace_party_member(
        replacement_character: characters::CharacterId,
        old_character: characters::CharacterId,
    ) -> _;
    0x27 find_party_member(#[asset("character")] character_or_slot: characters::CharacterId) -> _;
    0x28 set_actor_orientation(
        #[actor("character")] actor_id: i32,
        operation: scenario::HeadingOperation, value: i32,
    );
    0x29 [writes = []] learn_title(#[asset("title")] packed_title: characters::TitleId);
    0x2a get_title(
        #[asset("character")] character: characters::CharacterId,
        #[asset("title")] packed_title: characters::TitleId,
    ) -> _;
    0x2b get_equipped_item(
        #[asset("character")] character_id: characters::CharacterId,
        slot: items::EquipmentSlot,
    ) -> items::ItemId;
    0x2c equip_item(
        #[asset("character")] character_id: characters::CharacterId,
        #[asset("item")] item_id: items::ItemId,
    );
    0x2d unequip_item(
        #[asset("character")] character_id: characters::CharacterId,
        slot: items::EquipmentSlot,
    );
    0x2e learn_technique(
        #[asset("character")] character_id: characters::CharacterId,
        #[asset("arte")] technique_id: techniques::TechniqueId,
    );
    0x2f has_technique(
        #[asset("character")] character_id: characters::CharacterId,
        #[asset("arte")] technique_id: techniques::TechniqueId,
    ) -> _;

    0x30 create_automatic_line_trigger(record_key, x0, y0, z0, x1, y1, z1, height);
    0x31 remove_automatic_event_triggers(record_key);
    0x32 create_touch_line_trigger(record_key, x0, y0, z0, x1, y1, z1, height);
    0x33 remove_touch_triggers(record_key);

    /// Includes party damage and TP drain as well as rest and revival.
    0x34 adjust_party_vitals(mode: scenario::PartyVitalsMode);
    0x35 create_treasure_chest(
        #[asset("flag")] treasure_flag: treasure::TreasureFlag,
        #[asset("item")] reward: i32, kind: treasure::TreasureKind,
        x: i32, y: i32, z: i32, yaw: i32,
    );
    0x36 is_treasure_opened(#[asset("flag")] treasure_flag: treasure::TreasureFlag) -> _;
    0x37 start_battle_simple(
        #[asset("formation")] formation_id: battle::FormationId,
        #[asset("arena")] arena_id: battle::ArenaId,
        defeat_flags: battle::BattleDefeatPolicy,
    ) -> battle::BattleOutcome;
    0x38 [unknown_return] discard_2_arguments(arg0, arg1);
    0x39 spawn_event(event_key) -> _;

    /// Takes the background event handle returned by spawn_event.
    0x3a release_event(event_handle);
    0x3b create_confirmed_line_trigger(
        record_key, value_10, value_12, value_14,
        x0, y0, z0,
        x1, y1, z1, height,
    );
    0x3c create_confirmed_triangle_trigger(
        key, action, destination, preload,
        x1, y1, z1,
        x2, y2, z2,
        x3, y3, z3, height,
    );
    0x3d create_confirmed_area_trigger(
        key, action, destination, preload,
        x1, y1, z1,
        x2, y2, z2,
        x3, y3, z3, x4, y4, z4, height,
    );
    0x3e remove_confirmed_triggers(record_key);
    0x3f control_event(event_handle: i32, command: scenario::EventControl);

    0x40 [yields] change_field(
        #[asset("field")] field_id: fields::FieldId,
        #[asset("world_location")] x: i32, y: i32, z: i32, yaw: i32,
    );
    0x41 get_current_field() -> fields::FieldId;
    0x42 configure_scenery_animation(
        layer: scenario::SceneryLayer, channel: scenario::SceneryAnimationChannel,
        #[asset("animation")] resource_id: i32, start_frame: i32, rate: i32,
        flags: scenario::AnimationFlag,
    );
    0x43 clear_scenery_animation(
        layer: scenario::SceneryLayer, channel: scenario::SceneryAnimationChannel,
    );
    0x44 seek_scenery_animation(
        layer: scenario::SceneryLayer, channel: scenario::SceneryAnimationChannel, frame: i32,
    );
    0x45 set_scenery_animation_rate(
        layer: scenario::SceneryLayer, channel: scenario::SceneryAnimationChannel, rate: i32,
    );
    0x46 configure_rendering(command: scenario::RenderingCommand, value: i32);
    0x47 [unknown_return] native_47();
    0x48 preload_field(#[asset("field")] field_id: fields::FieldId);
    0x49 set_treasure_model(kind: treasure::TreasureKind, #[asset("field_model")] resource_id: i32);
    0x4a shake_camera(amplitude, decay_ticks, hold_ticks);
    0x4b create_overlay(
        #[actor("character")] actor_id, #[asset("overlay")] resource,
        x, y,
        width, height,
        angle,
        red, green, blue, alpha, fade_in_ticks, depth_or_caption_hold,
    );
    0x4c play_world_cinematic(
        #[asset("world_cinematic")] cinematic,
        #[asset("field")] destination, #[asset("world_location")] x_or_landmark, y, z,
        heading_or_direction,
    );
    0x4d set_trigger_metadata(record_key, value_10, value_12, value_14);
    0x4e set_touch_trigger_metadata(record_key, action_hint, preload_hint, destination_hint);
    0x4f set_effect_setting(effect_index, selector, value0, value1, value2);

    0x50 audio_command(#[asset("music")] command: music::MusicId);
    0x51 [writes = []] set_audio_fade(selector, limit, amount);
    0x52 [writes = []] play_sound_simple(
        #[asset("sound")] sound_id: effects::EffectId, pan_offset: i32,
    );
    0x53 set_actor_ambient_sound(
        #[actor("character")] actor_id: i32,
        #[asset("sound")] sound_id: effects::EffectId, volume: i32, radius: i32,
    );
    0x54 play_movie_blocking(#[asset("movie")] field_or_resource_id);
    0x55 [unknown_return] play_sound_full_volume(sound_id: effects::EffectId, pan_offset: i32);
    0x56 [writes = []] play_voice(#[asset("sound")] media_id);
    0x57 [writes = []] create_portrait(
        #[actor] portrait_id: i32, #[asset("portrait")] resource_id: skits::PortraitId,
        x: i32, y: i32,
        width: i32, height: i32,
        angle: i32,
        red: i32, green: i32, blue: i32, alpha: i32,
        fade_ticks: i32,
        // Packed selector for a pose recipe.
        timeline: i32,
    );
    0x58 [writes = []] load_portrait(#[asset("portrait")] resource_id: skits::PortraitId) -> _;
    0x59 [writes = []] wait_media_position(position);
    0x5a set_character_costume(
        #[asset("character")] character: characters::CharacterId,
        #[asset("costume")] costume_or_minus_one: i32,
    ) -> _;
    0x5c create_ring_station(
        #[actor("character")] actor_id,
        x, y, z, unused_4, #[asset("field_model")] resource_id,
    );
    0x5d return_field_control(action_id);
    0x5e [writes = []] scale_portrait(#[actor] portrait_id, scale_percent, ticks);
    0x5f map_camera_track_position(
        mode, position, start, end, reserved0, reserved1, reserved2, reserved3,
    );

    0x60 disable_mapped_input();
    0x61 enable_mapped_input();
    0x62 is_mapped_input_disabled() -> _;
    0x63 set_transition_mode(mode: scenario::TransitionMode, duration: i32);
    0x64 [yields] yield_command(
        command: scenario::WaitCondition,
        #[asset("character")] #[asset("portrait")] #[asset("sound")] value: i32,
    );
    0x65 [writes = []] random_mod(divisor) -> _;
    0x66 [yields, writes = [0x24]] show_choice(
        slot: scenario::DialogueSlot, first_line: i32, last_line: i32, timeout: i32, flags: i32,
    ) -> _;
    0x67 [yields] open_menu(#[asset("shop")] #[asset("crafting-vendor")] selector) -> _;
    0x68 [writes = []] set_event_bit(#[asset("flag")] bit: story::StoryFlag);
    0x69 clear_event_bit(#[asset("flag")] bit: story::StoryFlag);
    0x6a test_event_bit(#[asset("flag")] bit: story::StoryFlag) -> _;
    0x6b add_gald(amount) -> _;
    0x6c is_debug_session() -> _;
    0x6d configure_session(command: scenario::SessionCommand, value: i32) -> _;
    0x6e rumble_controller(controller_port, duration_ticks, brake_on_stop);
    0x6f sin_degrees(arg0) -> _;

    0x70 cos_degrees(arg0) -> _;
    0x71 [yields] show_number_input(
        slot: scenario::DialogueSlot, initial: i32, minimum: i32, maximum: i32, wrap_digits: i32,
    ) -> _;

    /// Writes the synopsis status and extra byte, recording the level and timestamp.
    0x72 set_synopsis_record(record_id, status, extra);
    0x73 create_circle_trigger(key, x, y, z, radius, height);
    0x74 create_automatic_circle_trigger(key, x, y, z, radius, height);
    0x75 create_confirmed_circle_trigger(
        key, interaction, destination, entry,
        x, y, z, radius, height,
    );
    0x76 adjust_overlimit(character_id: characters::CharacterId, delta: i32) -> _;
    0x77 [writes = []] adjust_character_affinity(
        #[asset("character")] character_id: characters::CharacterId, delta: i32,
    ) -> _;
    0x78 configure_sorcerers_ring(
        mode: scenario::SorcerersRingMode, variant: i32,
    ) -> scenario::SorcerersRingMode;
    0x79 set_player_size(small, unused_1, unused_2, unused_3);
    0x7a rank_character_affinity(
        rank, include_member_2, include_member_3, include_member_4, include_member_5,
        include_member_6, include_member_7, include_member_8, include_member_9,
    ) -> characters::CharacterId;
    0x7b create_sealed_save_point(x: i32, y: i32, z: i32, unlock_flag: story::StoryFlag);
    0x7c scaled_square_root(value) -> _;
    0x7d [writes = []] discard_value(value);
    0x7e preload_voice_bank(
        voice_reference: resources::VoiceArchiveReference,
        bank_slot: scenario::VoiceBankSlot,
    );
    0x7f read_actor_local_offset(
        space, #[actor("character")] actor,
        angle,
        x, y, z, pitch, yaw, roll,
    );

    0x80 [unknown_return] native_80(arg0, arg1, arg2);
    0x81 configure_ex_gem(
        #[asset("character")] character: characters::CharacterId, slot: i32, level: i32,
        #[asset("ex-skill")] skill: characters::ExSkillId,
    );
    0x82 [writes = []] set_dialogue_slot_flag(
        slot: scenario::DialogueSlot, operation: scenario::DialogueFlagOperation, enabled: i32,
    );
    0x83 [yields] play_skit(
        #[asset("skit")] skit_id: skits::SkitId, skippable: i32, repeat_if_seen: i32,
    );
    0x84 is_skit_viewed(#[asset("skit")] skit: skits::SkitId) -> _;
    0x85 atan2_degrees(y, x) -> _;
    0x86 forget_technique(
        #[asset("character")] character_id: characters::CharacterId,
        #[asset("arte")] technique_id: techniques::TechniqueId,
    );
    0x87 forget_title(#[asset("title")] packed_title: characters::TitleId);
    0x88 forget_recipe(#[asset("recipe")] recipe_id: recipes::RecipeId);
    0x89 snapshot_party(operation: scenario::PartySnapshotOperation);
    0x8a configure_figurine(
        operation: figurines::FigurineOperation,
        #[asset("figurine")] figurine_id: figurines::FigurineId,
    ) -> _;
    0x8b add_grade(amount) -> _;
    0x8c set_equipped_title(
        #[asset("character")] character_id: characters::CharacterId,
        #[asset("title")] title_id: characters::TitleId,
    ) -> characters::TitleId;
    0x8d set_character_name(#[asset("character")] character: characters::CharacterId, message: i32);

    /// Reads the status byte of the saved synopsis record.
    0x8e get_synopsis_status(record_id) -> _;
    0x8f [unknown_return] native_8f();

    0x90 [writes = []] actor_exists(#[actor("character")] actor_id) -> _;
    0x91 [unknown_return, yields] open_rename_menu(character_id: characters::CharacterId);
    0x92 field_system(
        command: fields::FieldSystemCommand,
        #[asset("character")] argument: i32,
    ) -> _;
    0x93 configure_battle_camera(command, arg0, arg1, arg2, arg3, arg4, arg5) -> _;
    0x94 stage_opcode_148(arg0, arg1, arg2, arg3, arg4, arg5, arg6) -> _;
    0x95 create_triangle_trigger(record_key, x0, y0, z0, x1, y1, z1, x2, y2, z2, height);
    0x96 create_area_trigger(record_key, x0, y0, z0, x1, y1, z1, x2, y2, z2, x3, y3, z3, height);
    0x97 get_event_actor() -> _;
    0x98 resolve_script_resource(
        #[asset("animation")] #[asset("camera")]
        #[asset("overlay")] #[asset("field_model")] packed_resource,
    ) -> _;
    0x99 is_script_resource_ready(resource_slot) -> _;
    0x9a release_script_resource(encoded_resource) -> _;
    0x9b configure_actor_animation(
        #[actor("character")] actor_id: i32,
        #[asset("animation")] #[asset("field_model")] resource_id: i32, resource_index: i32,
        duration_or_frame: i32, flags: scenario::AnimationFlag,
    );
    0x9c set_actor_animation_flags(
        #[actor("character")] actor_id: i32,
        flags: scenario::AnimationFlag,
    );
    0x9d native_9d(arg0) -> _;
    0x9e is_actor_animation_finished(#[actor("character")] actor_id) -> _;
    0x9f set_actor_animation_property(
        #[actor("character")] actor_id: i32,
        property: scenario::AnimationProperty, value: i32,
    ) -> _;

    0xa0 select_camera(camera: scenario::CameraSelector) -> _;
    0xa1 set_camera_property(property: scenario::CameraProperty, value: i32) -> _;
    0xa2 get_camera_property(property: scenario::CameraProperty) -> _;
    0xa3 set_camera_eye(mode, x, y, z);

    /// Sets the orbit angles and distance for the active or entry camera.
    0xa4 set_camera_orbit(x_degrees, y_degrees, z_degrees, distance);
    0xa5 set_camera_orbit_angles(x_degrees, y_degrees, z_degrees);
    0xa6 set_camera_target_actor(#[actor("character")] actor_id);

    /// Adds this offset to the followed actor's position when computing the target.
    0xa7 set_camera_target_offset(x, y, z);
    0xa8 configure_camera_parameters(
        parameter0, parameter1, parameter2, parameter3, parameter4, parameter5, global_5c,
        global_60,
    );
    0xa9 reset_camera_bounds();
    0xaa [unknown_return] native_aa(arg0, arg1, arg2, arg3, arg4, arg5, arg6);
    0xab configure_screen_copy(command: scenario::ScreenCopyCommand, depth_hundredths: i32) -> _;

    /// Mode 1 enables exponential-squared perspective fog. Other modes disable it.
    0xac configure_camera_fog(mode, start_distance, end_distance, red, green, blue);
    0xad play_camera_track(
        #[asset("camera")] resource_handle: i32,
        start_mode: scenario::CameraTrackStart,
        repeat_mode: scenario::CameraTrackRepeat,
    );
    0xae configure_camera_track(
        operation: scenario::CameraTrackCommand,
        #[asset("character")] value: i32,
    ) -> _;
    0xaf stop_camera_track();

    0xb0 measure_actor_geometry(
        operation: scenario::GeometryQuery,
        #[actor("character")] first_actor_id: i32,
        #[actor("character")] second_actor_id: i32,
    ) -> _;
    0xb1 wait_actor_animation_frame(#[actor("character")] actor_id, frame);
    0xb2 set_actor_face(#[actor("character")] actor_id, mode);
    0xb3 set_actor_mouth(#[actor("character")] actor_id, behavior);
    0xb4 find_actor_body_part(
        #[actor("character")] actor_id: i32,
        body_part: scenario::BodyPartId,
    ) -> _;
    0xb5 configure_actor_bone_rotation(
        #[actor("character")] actor_id: i32,
        controller_slot: scenario::BoneControllerSlot, bone_index: i32,
        rotation_x: i32, rotation_z: i32, rotation_y: i32,
    );
    0xb6 turn_actor_head(#[actor("character")] actor_id, neck_slot, head_slot, x, y, z);
    0xb7 attach_actor_to_member(
        #[actor("character")] actor_id, #[actor("character")] owner_id, member_index,
    );
    0xb8 [writes = []] read_mapped_input(player, mapping) -> _;
    0xb9 create_scene_actor(
        #[actor("character")] actor_id,
        x, y, z, heading, #[asset("field_model")] resource, behavior, speed,
    );
    0xba spawn_collision_actor(
        #[actor("character")] actor_id,
        x, y, z, heading, #[asset("field_model")] #[asset("character")] resource, behavior, speed,
    );
    0xbb spawn_scenery_actor(
        #[actor("character")] actor_id,
        x, y, z, heading, #[asset("field_model")] #[asset("character")] resource, behavior, speed,
    );
    0xbc find_actor_node(#[actor("character")] actor_id, name_index) -> _;

    /// Reads one of six per-instance native result registers.
    0xbd read_result_register(register: scenario::ResultRegister) -> _;
    0xbe read_actor_offset(command, #[actor("character")] actor, heading_offset, distance, unused);
    0xbf create_effect_emitter(
        #[actor("character")] actor: i32,
        x: i32, y: i32, z: i32, #[asset("field_model")] model: i32,
        recipe: scenario::EmitterRecipe, priority: i32, movement_speed: i32, parameter0: i32,
        parameter1: i32, parameter2: i32, parameter3: i32, parameter4: i32, parameter5: i32,
        parameter6: i32, parameter7: i32, parameter8: i32, parameter9: i32,
    );

    0xc0 configure_battle_control(
        party_slot: battle::BattleControlSlot,
        mode: battle::BattleControlMode,
    ) -> _;
    0xc1 configure_actor_attachment(
        #[actor("character")] actor_id: i32,
        controller_slot: scenario::BoneControllerSlot, bone_index: i32,
        rotation_x: i32, rotation_z: i32, rotation_y: i32,
        duration: i32,
    );
    0xc2 configure_actor_head_neck(
        #[actor("character")] actor_id, neck_value, head_value,
        x, y, z, scale,
    );
    0xc3 configure_actor_bone_translation(
        #[actor("character")] actor_id: i32,
        controller_slot: scenario::BoneControllerSlot, bone_index: i32,
        x: i32, y: i32, z: i32,
        duration: i32,
    );
    0xc4 configure_actor_bone_scale(
        #[actor("character")] actor_id: i32,
        controller_slot: scenario::BoneControllerSlot, bone_index: i32, scale_x_percent: i32,
        scale_y_percent: i32, scale_z_percent: i32,
        duration: i32,
    );

    /// Shows or hides a model node. Node index -1 skips the request.
    0xc5 set_actor_node_visibility(#[actor("character")] actor_id, node_index, visible);
    0xc6 create_enemy_source(
        #[actor("character")] source_actor,
        #[actor("character")] enemy_actor,
        #[asset("encounter-pool")] encounter_pool_id,
        #[asset("arena")] arena,
        x, y, z, heading, normal_speed, alert_speed, event,
        #[asset("field_model")] resource, behavior, random_turns, chase_on_sight, radius,
        unused_enemy_parameter, respawn_delay, spawn_count, unused_source_parameter_a,
        unused_source_parameter_b,
    );
    0xc7 has_recipe(#[asset("recipe")] recipe_id: recipes::RecipeId) -> _;
    0xc8 learn_recipe(#[asset("recipe")] recipe_id: recipes::RecipeId);
    0xc9 get_cooking_rank(character_id: characters::CharacterId, recipe_id: recipes::RecipeId) -> _;
    0xca raise_party_member_level(
        #[asset("character")] character_id: characters::CharacterId, level: i32,
    );
    0xcb transform_actor_node(operation, #[actor("character")] actor_id, node, x, y, z);
    0xcc read_actor_attachment(#[actor("character")] actor_id, bone_index);
    0xcd start_battle(
        #[asset("formation")] formation_id: battle::FormationId,
        #[asset("arena")] arena_id: battle::ArenaId,
        defeat_flags: battle::BattleDefeatPolicy,
        #[asset("music")] music_id: i32, arg4: i32, arg5: i32, arg6: i32, arg7: i32, arg8: i32,
        arg9: i32, arg10: i32, arg11: i32,
    ) -> battle::BattleOutcome;
    0xce stage_opcode_206(arg1, arg0, arg2, arg3, arg4, arg5, arg6) -> _;
    0xcf native_cf(arg0, arg1) -> _;

    0xd0 create_particle(
        #[asset("particle")] sprite: scenario::ParticleRecipe,
        lifetime: i32,
        x: i32, y: i32, z: i32, velocity_x: i32, velocity_y: i32, velocity_z: i32, size: i32,
        alpha: i32, fade: i32, palette: i32, variant: i32,
    ) -> _;
    0xd1 set_effect_property(
        effect_handle: i32, property: scenario::EffectProperty, value: i32,
    ) -> _;
    0xd2 bind_effect_texture(slot, #[asset("overlay")] resource, image);
    0xd3 create_effect_object(
        #[asset("particle")] sprite: scenario::ParticleRecipe,
        lifetime: i32,
        x: i32, y: i32, z: i32, direction_x: i32, direction_y: i32, direction_z: i32,
        speed_percent: i32, size: i32, alpha: i32, fade: i32, palette: i32, variant: i32,
    ) -> _;
    0xd4 native_d4(
        arg0, arg1, arg2, arg3, arg4, arg5, arg6, arg7, arg8, arg9, arg10, arg11, arg12,
    ) -> _;
    0xd5 native_d5(
        arg0, arg1, arg2, arg3, arg4, arg5, arg6, arg7, arg8, arg9, arg10, arg11, arg12,
    ) -> _;
    0xd6 spawn_interaction_actor(
        #[actor("character")] actor_id,
        x, y, z, heading, #[asset("field_model")] resource, behavior, speed,
    );
    0xd7 camera_path_command(
        operation: scenario::CameraPathCommand,
        #[asset("character")] x_or_value: i32, y_or_value: i32, z_or_value: i32,
        timing_or_offset_z: i32, auxiliary: i32,
    );
    0xd8 reset_field_ticks();
    0xd9 get_field_ticks() -> _;
    0xda set_ring_timer(arg0);
    0xdb get_ring_timer() -> _;
    0xdc mark_treasure_opened(#[asset("flag")] treasure_flag: treasure::TreasureFlag);
    0xdd create_model_particle(
        #[asset("field_model")] model,
        lifetime,
        x, y, z,
        rotation_x, rotation_y, rotation_z, scale_percent, alpha, alpha_delta,
    ) -> _;
    0xde set_model_particle_property(
        handle: i32, property: scenario::ModelParticleProperty, value: i32,
    ) -> _;
    0xdf get_item_stack_limit() -> _;

    0xe0 [writes = []] play_sound(
        #[asset("sound")] sound_id: effects::EffectId, pan_offset: i32, volume: i32,
        binding_index: i32,
    );
    0xe1 configure_sound(binding_index: i32, operation: scenario::SoundSlotOperation, value: i32);
    0xe2 play_actor_sound(
        #[actor("character")] actor_id: i32,
        #[asset("sound")] sound_id: effects::EffectId, volume: i32, radius: i32,
    );
    0xe3 reset_scenario_ticks();
    0xe4 get_scenario_ticks() -> _;
    0xe5 set_field_countdown(ticks);
    0xe6 get_field_countdown() -> _;
    0xe7 configure_battle_rules(rule: scenario::BattleRule, value: i32) -> _;
    0xe8 recipe_proficiency(
        #[asset("character")] character_id: characters::CharacterId,
        #[asset("recipe")] recipe_id: recipes::RecipeId, amount: i32,
    ) -> _;
    0xe9 select_audio_bank(resource_handle);
    0xea set_sound_reverb(arg0);
    0xeb configure_monster_knowledge(
        #[asset("monster")] monster: monsters::MonsterId, flags: i32,
    ) -> _;
    0xec trigger_exists(kind: scenario::TriggerKind, key: i32) -> _;
    0xed get_replay_skit(index) -> _;
    0xee [yields] preview_skit(#[asset("skit")] skit_id: skits::SkitId);

    0xf0 get_skit_ticks() -> _;
    0xf1 [writes = []] set_portrait_talking(
        #[actor] portrait_id: i32, mode: skits::PortraitTalkMode,
    );
    0xf2 [unknown_return] discard_argument(value);
    0xf3 [unknown_return, yields] wait_skit_ticks(tick);
    0xf4 set_skit_subtitle(#[actor] portrait_id, unused, message);
}

impl TryFrom<u8> for NativeCall {
    type Error = u8;

    fn try_from(opcode: u8) -> Result<Self, u8> {
        Self::from_opcode(opcode).ok_or(opcode)
    }
}

impl From<NativeCall> for u8 {
    fn from(call: NativeCall) -> Self {
        call as u8
    }
}
