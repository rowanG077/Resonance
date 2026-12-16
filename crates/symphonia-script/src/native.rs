//! Typed IDs for the GQSEAF native-call ABI. Interpreter control-flow opcodes
//! are separate. Numbered variants identify catalogued calls whose meaning is
//! unresolved; having an ID does not imply that a runtime handler is registered.

use crate::semantics::NativeProcedure;

/// An actor slot uses scene-dependent selectors. An optional family, as in
/// `#[actor("character")]`, also accepts assets. Portrait slots are numeric.
/// Signatures name the public script call and its arguments. An underscore marks
/// an unaudited word type. A missing return annotation means void unless the
/// return behavior is unknown. Missing writes are unknown; an empty list is audited.
#[asset_schema_derive::native_abi]
trait Gqseaf {
    /// The first four opcodes are dispatched by the interpreter.
    #[native(opcode = 0x01, control_flow)]
    fn jump();
    #[native(opcode = 0x02, control_flow)]
    fn call();
    #[native(opcode = 0x03, control_flow)]
    fn r#return();
    #[native(opcode = 0x04, control_flow)]
    fn branch_false();
    #[native(opcode = 0x0a)]
    fn close_dialogue(slot: scenario::DialogueSlot);
    #[native(opcode = 0x0b, unknown_return)]
    fn expand_message(message: _);
    #[native(opcode = 0x0c)]
    fn configure_dialogue(
        slot: scenario::DialogueSlot,
        flags: scenario::DialogueFlag,
        attachment: scenario::DialogueAnchor,
        #[actor("character")] actor_id: i32,
        x: i32,
        y: i32,
        primary_message: i32,
        secondary_message: i32,
    );
    #[native(opcode = 0x0d)]
    fn get_dialogue_status(slot: scenario::DialogueSlot) -> scenario::DialogueStatus;
    #[native(opcode = 0x0e)]
    fn create_save_point(x: _, y: _, z: _, reserved: _);
    #[native(opcode = 0x0f)]
    fn start_enemy_battle(
        #[actor("character")] actor_id: i32,
        defeat_policy: battle::BattleDefeatPolicy,
    ) -> battle::BattleOutcome;
    #[native(opcode = 0x10)]
    fn spawn_actor(
        #[actor("character")] actor_id: _,
        x: _,
        y: _,
        z: _,
        yaw: _,
        #[asset("field_model")]
        #[asset("character")]
        resource_id: _,
        movement_kind: _,
        speed_or_emote_duration: _,
    );
    #[native(opcode = 0x11, unknown_return)]
    fn discard_14_arguments(
        arg0: _,
        arg1: _,
        arg2: _,
        arg3: _,
        arg4: _,
        arg5: _,
        arg6: _,
        arg7: _,
        arg8: _,
        arg9: _,
        arg10: _,
        arg11: _,
        arg12: _,
        arg13: _,
    );
    #[native(opcode = 0x12, writes = [])]
    fn despawn_actor(#[actor("character")] actor_id: _);
    #[native(opcode = 0x13)]
    fn get_actor_heading(#[actor("character")] actor_id: _) -> _;
    #[native(opcode = 0x14)]
    fn set_actor_heading(#[actor("character")] actor_id: _, value: _);
    #[native(opcode = 0x15)]
    fn is_actor_moving(#[actor("character")] actor_id: _) -> _;
    #[native(opcode = 0x16, writes = [])]
    fn move_actor(#[actor("character")] actor_id: _, x: _, y: _, z: _, speed_or_duration: _);
    #[native(opcode = 0x17, unknown_return)]
    fn native_17(arg0: _, arg1: _);
    #[native(opcode = 0x18)]
    fn move_actor_relative(
        #[actor("character")] actor_id: _,
        heading_degrees: _,
        distance: _,
        speed_or_duration: _,
        facing: _,
    );
    #[native(opcode = 0x19, writes = [])]
    fn set_actor_position(#[actor("character")] actor_id: _, x: _, y: _, z: _);
    #[native(opcode = 0x1a)]
    fn face_actor_after_movement(#[actor("character")] actor_id: _, heading_degrees: _);
    #[native(opcode = 0x1b)]
    fn despawn_actor_after_movement(#[actor("character")] actor_id: _);
    #[native(opcode = 0x1c, writes = [])]
    fn get_actor_property(
        #[actor("character")] actor_id: i32,
        property: scenario::ActorProperty,
    ) -> _;
    #[native(opcode = 0x1d, writes = [])]
    fn set_actor_property(
        #[actor("character")] actor_id: i32,
        property: scenario::ActorProperty,
        #[asset("encounter-pool")]
        #[asset("arena")]
        value: i32,
    ) -> _;
    #[native(opcode = 0x1e)]
    fn set_actor_path_point(
        #[actor("character")] actor_id: _,
        point: _,
        x: _,
        y: _,
        z: _,
        reverse: _,
    );
    #[native(opcode = 0x1f)]
    fn spawn_enemy_actor(
        #[actor("character")] actor_id: _,
        #[asset("encounter-pool")] encounter_pool_id: _,
        #[asset("arena")] arena_id: _,
        x: _,
        y: _,
        z: _,
        yaw: _,
        normal_speed: _,
        alert_speed: _,
        event_key: _,
        #[asset("field_model")] resource_id: _,
        behavior: _,
        random_turns: _,
        alert_response: _,
        radius: _,
        unused: _,
    );
    #[native(opcode = 0x20, writes = [])]
    fn change_item_count(#[asset("item")] item_id: items::ItemId, amount: i32) -> _;
    #[native(opcode = 0x21)]
    fn get_item_count(#[asset("item")] item_id: items::ItemId) -> _;
    #[native(opcode = 0x22)]
    fn select_party_member(
        #[asset("character")] member_or_mode: characters::CharacterId,
    ) -> characters::CharacterId;
    #[native(opcode = 0x23)]
    fn set_player_model(#[asset("field_model")] resource: _);
    #[native(opcode = 0x24)]
    fn add_party_member(#[asset("character")] input_value: characters::CharacterId) -> _;
    #[native(opcode = 0x25)]
    fn remove_party_member(#[asset("character")] character_id: characters::CharacterId) -> _;
    #[native(opcode = 0x26)]
    fn replace_party_member(
        replacement_character: characters::CharacterId,
        old_character: characters::CharacterId,
    ) -> _;
    #[native(opcode = 0x27)]
    fn find_party_member(#[asset("character")] character_or_slot: characters::CharacterId) -> _;
    #[native(opcode = 0x28)]
    fn set_actor_orientation(
        #[actor("character")] actor_id: i32,
        operation: scenario::HeadingOperation,
        value: i32,
    );
    #[native(opcode = 0x29, writes = [])]
    fn learn_title(#[asset("title")] packed_title: characters::TitleId);
    #[native(opcode = 0x2a)]
    fn get_title(
        #[asset("character")] character: characters::CharacterId,
        #[asset("title")] packed_title: characters::TitleId,
    ) -> _;
    #[native(opcode = 0x2b)]
    fn get_equipped_item(
        #[asset("character")] character_id: characters::CharacterId,
        slot: items::EquipmentSlot,
    ) -> items::ItemId;
    #[native(opcode = 0x2c)]
    fn equip_item(
        #[asset("character")] character_id: characters::CharacterId,
        #[asset("item")] item_id: items::ItemId,
    );
    #[native(opcode = 0x2d)]
    fn unequip_item(
        #[asset("character")] character_id: characters::CharacterId,
        slot: items::EquipmentSlot,
    );
    #[native(opcode = 0x2e)]
    fn learn_technique(
        #[asset("character")] character_id: characters::CharacterId,
        #[asset("arte")] technique_id: techniques::TechniqueId,
    );
    #[native(opcode = 0x2f)]
    fn has_technique(
        #[asset("character")] character_id: characters::CharacterId,
        #[asset("arte")] technique_id: techniques::TechniqueId,
    ) -> _;
    #[native(opcode = 0x30)]
    fn create_automatic_line_trigger(
        record_key: _,
        x0: _,
        y0: _,
        z0: _,
        x1: _,
        y1: _,
        z1: _,
        height: _,
    );
    #[native(opcode = 0x31)]
    fn remove_automatic_event_triggers(record_key: _);
    #[native(opcode = 0x32)]
    fn create_touch_line_trigger(
        record_key: _,
        x0: _,
        y0: _,
        z0: _,
        x1: _,
        y1: _,
        z1: _,
        height: _,
    );
    #[native(opcode = 0x33)]
    fn remove_touch_triggers(record_key: _);
    /// Includes party damage and TP drain as well as rest and revival.
    #[native(opcode = 0x34)]
    fn adjust_party_vitals(mode: scenario::PartyVitalsMode);
    #[native(opcode = 0x35)]
    fn create_treasure_chest(
        #[asset("flag")] treasure_flag: treasure::TreasureFlag,
        #[asset("item")] reward: i32,
        kind: treasure::TreasureKind,
        x: i32,
        y: i32,
        z: i32,
        yaw: i32,
    );
    #[native(opcode = 0x36)]
    fn is_treasure_opened(#[asset("flag")] treasure_flag: treasure::TreasureFlag) -> _;
    #[native(opcode = 0x37)]
    fn start_battle_simple(
        #[asset("formation")] formation_id: battle::FormationId,
        #[asset("arena")] arena_id: battle::ArenaId,
        defeat_flags: battle::BattleDefeatPolicy,
    ) -> battle::BattleOutcome;
    #[native(opcode = 0x38, unknown_return)]
    fn discard_2_arguments(arg0: _, arg1: _);
    #[native(opcode = 0x39)]
    fn spawn_event(event_key: _) -> _;
    /// Takes the background event handle returned by spawn_event.
    #[native(opcode = 0x3a)]
    fn release_event(event_handle: _);
    #[native(opcode = 0x3b)]
    fn create_confirmed_line_trigger(
        record_key: _,
        value_10: _,
        value_12: _,
        value_14: _,
        x0: _,
        y0: _,
        z0: _,
        x1: _,
        y1: _,
        z1: _,
        height: _,
    );
    #[native(opcode = 0x3c)]
    fn create_confirmed_triangle_trigger(
        key: _,
        action: _,
        destination: _,
        preload: _,
        x1: _,
        y1: _,
        z1: _,
        x2: _,
        y2: _,
        z2: _,
        x3: _,
        y3: _,
        z3: _,
        height: _,
    );
    #[native(opcode = 0x3d)]
    fn create_confirmed_area_trigger(
        key: _,
        action: _,
        destination: _,
        preload: _,
        x1: _,
        y1: _,
        z1: _,
        x2: _,
        y2: _,
        z2: _,
        x3: _,
        y3: _,
        z3: _,
        x4: _,
        y4: _,
        z4: _,
        height: _,
    );
    #[native(opcode = 0x3e)]
    fn remove_confirmed_triggers(record_key: _);
    #[native(opcode = 0x3f)]
    fn control_event(event_handle: i32, command: scenario::EventControl);
    #[native(opcode = 0x40, yields)]
    fn change_field(
        #[asset("field")] field_id: fields::FieldId,
        #[asset("world_location")] x: i32,
        y: i32,
        z: i32,
        yaw: i32,
    );
    #[native(opcode = 0x41)]
    fn get_current_field() -> fields::FieldId;
    #[native(opcode = 0x42)]
    fn configure_scenery_animation(
        layer: scenario::SceneryLayer,
        channel: scenario::SceneryAnimationChannel,
        #[asset("animation")] resource_id: i32,
        start_frame: i32,
        rate: i32,
        flags: scenario::AnimationFlag,
    );
    #[native(opcode = 0x43)]
    fn clear_scenery_animation(
        layer: scenario::SceneryLayer,
        channel: scenario::SceneryAnimationChannel,
    );
    #[native(opcode = 0x44)]
    fn seek_scenery_animation(
        layer: scenario::SceneryLayer,
        channel: scenario::SceneryAnimationChannel,
        frame: i32,
    );
    #[native(opcode = 0x45)]
    fn set_scenery_animation_rate(
        layer: scenario::SceneryLayer,
        channel: scenario::SceneryAnimationChannel,
        rate: i32,
    );
    #[native(opcode = 0x46)]
    fn configure_rendering(command: scenario::RenderingCommand, value: i32);
    #[native(opcode = 0x47, unknown_return)]
    fn native_47();
    #[native(opcode = 0x48)]
    fn preload_field(#[asset("field")] field_id: fields::FieldId);
    #[native(opcode = 0x49)]
    fn set_treasure_model(kind: treasure::TreasureKind, #[asset("field_model")] resource_id: i32);
    #[native(opcode = 0x4a)]
    fn shake_camera(amplitude: _, decay_ticks: _, hold_ticks: _);
    #[native(opcode = 0x4b)]
    fn create_overlay(
        #[actor("character")] actor_id: _,
        #[asset("overlay")] resource: _,
        x: _,
        y: _,
        width: _,
        height: _,
        angle: _,
        red: _,
        green: _,
        blue: _,
        alpha: _,
        fade_in_ticks: _,
        depth_or_caption_hold: _,
    );
    #[native(opcode = 0x4c)]
    fn play_world_cinematic(
        #[asset("world_cinematic")] cinematic: _,
        #[asset("field")] destination: _,
        #[asset("world_location")] x_or_landmark: _,
        y: _,
        z: _,
        heading_or_direction: _,
    );
    #[native(opcode = 0x4d)]
    fn set_trigger_metadata(record_key: _, value_10: _, value_12: _, value_14: _);
    #[native(opcode = 0x4e)]
    fn set_touch_trigger_metadata(
        record_key: _,
        action_hint: _,
        preload_hint: _,
        destination_hint: _,
    );
    #[native(opcode = 0x4f)]
    fn set_effect_setting(effect_index: _, selector: _, value0: _, value1: _, value2: _);
    #[native(opcode = 0x50)]
    fn audio_command(#[asset("music")] command: music::MusicId);
    #[native(opcode = 0x51, writes = [])]
    fn set_audio_fade(selector: _, limit: _, amount: _);
    #[native(opcode = 0x52, writes = [])]
    fn play_sound_simple(#[asset("sound")] sound_id: effects::EffectId, pan_offset: i32);
    #[native(opcode = 0x53)]
    fn set_actor_ambient_sound(
        #[actor("character")] actor_id: i32,
        #[asset("sound")] sound_id: effects::EffectId,
        volume: i32,
        radius: i32,
    );
    #[native(opcode = 0x54)]
    fn play_movie_blocking(#[asset("movie")] field_or_resource_id: _);
    #[native(opcode = 0x55, unknown_return)]
    fn play_sound_full_volume(sound_id: effects::EffectId, pan_offset: i32);
    #[native(opcode = 0x56, writes = [])]
    fn play_voice(#[asset("sound")] media_id: _);
    #[native(opcode = 0x57, writes = [])]
    fn create_portrait(
        #[actor] portrait_id: i32,
        #[asset("portrait")] resource_id: skits::PortraitId,
        x: i32,
        y: i32,
        width: i32,
        height: i32,
        angle: i32,
        red: i32,
        green: i32,
        blue: i32,
        alpha: i32,
        fade_ticks: i32,
        // Packed selector into the executable's pose recipes.
        timeline: i32,
    );
    #[native(opcode = 0x58, writes = [])]
    fn load_portrait(#[asset("portrait")] resource_id: skits::PortraitId) -> _;
    #[native(opcode = 0x59, writes = [])]
    fn wait_media_position(position: _);
    #[native(opcode = 0x5a)]
    fn set_character_costume(
        #[asset("character")] character: characters::CharacterId,
        #[asset("costume")] costume_or_minus_one: i32,
    ) -> _;
    #[native(opcode = 0x5c)]
    fn create_ring_station(
        #[actor("character")] actor_id: _,
        x: _,
        y: _,
        z: _,
        unused_4: _,
        #[asset("field_model")] resource_id: _,
    );
    #[native(opcode = 0x5d)]
    fn return_field_control(action_id: _);
    #[native(opcode = 0x5e, writes = [])]
    fn scale_portrait(#[actor] portrait_id: _, scale_percent: _, ticks: _);
    #[native(opcode = 0x5f)]
    fn map_camera_track_position(
        mode: _,
        position: _,
        start: _,
        end: _,
        reserved0: _,
        reserved1: _,
        reserved2: _,
        reserved3: _,
    );
    #[native(opcode = 0x60)]
    fn disable_mapped_input();
    #[native(opcode = 0x61)]
    fn enable_mapped_input();
    #[native(opcode = 0x62)]
    fn is_mapped_input_disabled() -> _;
    #[native(opcode = 0x63)]
    fn set_transition_mode(mode: scenario::TransitionMode, duration: i32);
    #[native(opcode = 0x64, yields)]
    fn yield_command(
        command: scenario::WaitCondition,
        #[asset("character")]
        #[asset("portrait")]
        #[asset("sound")]
        value: i32,
    );
    #[native(opcode = 0x65, writes = [])]
    fn random_mod(divisor: _) -> _;
    #[native(opcode = 0x66, yields, writes = [0x24])]
    fn show_choice(
        slot: scenario::DialogueSlot,
        first_line: i32,
        last_line: i32,
        timeout: i32,
        flags: i32,
    ) -> _;
    #[native(opcode = 0x67, yields)]
    fn open_menu(
        #[asset("shop")]
        #[asset("crafting-vendor")]
        selector: _,
    ) -> _;
    #[native(opcode = 0x68, writes = [])]
    fn set_event_bit(#[asset("flag")] bit: story::StoryFlag);
    #[native(opcode = 0x69)]
    fn clear_event_bit(#[asset("flag")] bit: story::StoryFlag);
    #[native(opcode = 0x6a)]
    fn test_event_bit(#[asset("flag")] bit: story::StoryFlag) -> _;
    #[native(opcode = 0x6b)]
    fn add_gald(amount: _) -> _;
    #[native(opcode = 0x6c)]
    fn is_debug_session() -> _;
    #[native(opcode = 0x6d)]
    fn configure_session(command: scenario::SessionCommand, value: i32) -> _;
    #[native(opcode = 0x6e)]
    fn rumble_controller(controller_port: _, duration_ticks: _, brake_on_stop: _);
    #[native(opcode = 0x6f)]
    fn sin_degrees(arg0: _) -> _;
    #[native(opcode = 0x70)]
    fn cos_degrees(arg0: _) -> _;
    #[native(opcode = 0x71, yields)]
    fn show_number_input(
        slot: scenario::DialogueSlot,
        initial: i32,
        minimum: i32,
        maximum: i32,
        wrap_digits: i32,
    ) -> _;
    /// Writes the synopsis status and extra byte, recording the level and timestamp.
    #[native(opcode = 0x72)]
    fn set_synopsis_record(record_id: _, status: _, extra: _);
    #[native(opcode = 0x73)]
    fn create_circle_trigger(key: _, x: _, y: _, z: _, radius: _, height: _);
    #[native(opcode = 0x74)]
    fn create_automatic_circle_trigger(key: _, x: _, y: _, z: _, radius: _, height: _);
    #[native(opcode = 0x75)]
    fn create_confirmed_circle_trigger(
        key: _,
        interaction: _,
        destination: _,
        entry: _,
        x: _,
        y: _,
        z: _,
        radius: _,
        height: _,
    );
    #[native(opcode = 0x76)]
    fn adjust_overlimit(character_id: characters::CharacterId, delta: i32) -> _;
    #[native(opcode = 0x77, writes = [])]
    fn adjust_character_affinity(
        #[asset("character")] character_id: characters::CharacterId,
        delta: i32,
    ) -> _;
    #[native(opcode = 0x78)]
    fn configure_sorcerers_ring(
        mode: scenario::SorcerersRingMode,
        variant: i32,
    ) -> scenario::SorcerersRingMode;
    #[native(opcode = 0x79)]
    fn set_player_size(small: _, unused_1: _, unused_2: _, unused_3: _);
    #[native(opcode = 0x7a)]
    fn rank_character_affinity(
        rank: _,
        include_member_2: _,
        include_member_3: _,
        include_member_4: _,
        include_member_5: _,
        include_member_6: _,
        include_member_7: _,
        include_member_8: _,
        include_member_9: _,
    ) -> characters::CharacterId;
    #[native(opcode = 0x7b)]
    fn create_sealed_save_point(x: i32, y: i32, z: i32, unlock_flag: story::StoryFlag);
    #[native(opcode = 0x7c)]
    fn scaled_square_root(value: _) -> _;
    #[native(opcode = 0x7d, writes = [])]
    fn discard_value(value: _);
    #[native(opcode = 0x7e)]
    fn preload_voice_bank(
        voice_reference: resources::VoiceArchiveReference,
        bank_slot: scenario::VoiceBankSlot,
    );
    #[native(opcode = 0x7f)]
    fn read_actor_local_offset(
        space: _,
        #[actor("character")] actor: _,
        angle: _,
        x: _,
        y: _,
        z: _,
        pitch: _,
        yaw: _,
        roll: _,
    );
    #[native(opcode = 0x80, unknown_return)]
    fn native_80(arg0: _, arg1: _, arg2: _);
    #[native(opcode = 0x81)]
    fn configure_ex_gem(
        #[asset("character")] character: characters::CharacterId,
        slot: i32,
        level: i32,
        #[asset("ex-skill")] skill: characters::ExSkillId,
    );
    #[native(opcode = 0x82, writes = [])]
    fn set_dialogue_slot_flag(
        slot: scenario::DialogueSlot,
        operation: scenario::DialogueFlagOperation,
        enabled: i32,
    );
    #[native(opcode = 0x83, yields)]
    fn play_skit(#[asset("skit")] skit_id: skits::SkitId, skippable: i32, repeat_if_seen: i32);
    #[native(opcode = 0x84)]
    fn is_skit_viewed(#[asset("skit")] skit: skits::SkitId) -> _;
    #[native(opcode = 0x85)]
    fn atan2_degrees(y: _, x: _) -> _;
    #[native(opcode = 0x86)]
    fn forget_technique(
        #[asset("character")] character_id: characters::CharacterId,
        #[asset("arte")] technique_id: techniques::TechniqueId,
    );
    #[native(opcode = 0x87)]
    fn forget_title(#[asset("title")] packed_title: characters::TitleId);
    #[native(opcode = 0x88)]
    fn forget_recipe(#[asset("recipe")] recipe_id: recipes::RecipeId);
    #[native(opcode = 0x89)]
    fn snapshot_party(operation: scenario::PartySnapshotOperation);
    #[native(opcode = 0x8a)]
    fn configure_figurine(
        operation: figurines::FigurineOperation,
        #[asset("figurine")] figurine_id: figurines::FigurineId,
    ) -> _;
    #[native(opcode = 0x8b)]
    fn add_grade(amount: _) -> _;
    #[native(opcode = 0x8c)]
    fn set_equipped_title(
        #[asset("character")] character_id: characters::CharacterId,
        #[asset("title")] title_id: characters::TitleId,
    ) -> characters::TitleId;
    #[native(opcode = 0x8d)]
    fn set_character_name(#[asset("character")] character: characters::CharacterId, message: i32);
    /// Reads the status byte of the saved synopsis record.
    #[native(opcode = 0x8e)]
    fn get_synopsis_status(record_id: _) -> _;
    #[native(opcode = 0x8f, unknown_return)]
    fn native_8f();
    #[native(opcode = 0x90, writes = [])]
    fn actor_exists(#[actor("character")] actor_id: _) -> _;
    #[native(opcode = 0x91, unknown_return, yields)]
    fn open_rename_menu(character_id: characters::CharacterId);
    #[native(opcode = 0x92)]
    fn field_system(command: fields::FieldSystemCommand, #[asset("character")] argument: i32) -> _;
    #[native(opcode = 0x93)]
    fn configure_battle_camera(
        command: _,
        arg0: _,
        arg1: _,
        arg2: _,
        arg3: _,
        arg4: _,
        arg5: _,
    ) -> _;
    #[native(opcode = 0x94)]
    fn stage_opcode_148(arg0: _, arg1: _, arg2: _, arg3: _, arg4: _, arg5: _, arg6: _) -> _;
    #[native(opcode = 0x95)]
    fn create_triangle_trigger(
        record_key: _,
        x0: _,
        y0: _,
        z0: _,
        x1: _,
        y1: _,
        z1: _,
        x2: _,
        y2: _,
        z2: _,
        height: _,
    );
    #[native(opcode = 0x96)]
    fn create_area_trigger(
        record_key: _,
        x0: _,
        y0: _,
        z0: _,
        x1: _,
        y1: _,
        z1: _,
        x2: _,
        y2: _,
        z2: _,
        x3: _,
        y3: _,
        z3: _,
        height: _,
    );
    #[native(opcode = 0x97)]
    fn get_event_actor() -> _;
    #[native(opcode = 0x98)]
    fn resolve_script_resource(
        #[asset("animation")]
        #[asset("camera")]
        #[asset("overlay")]
        #[asset("field_model")]
        packed_resource: _,
    ) -> _;
    #[native(opcode = 0x99)]
    fn is_script_resource_ready(resource_slot: _) -> _;
    #[native(opcode = 0x9a)]
    fn release_script_resource(encoded_resource: _) -> _;
    #[native(opcode = 0x9b)]
    fn configure_actor_animation(
        #[actor("character")] actor_id: i32,
        #[asset("animation")]
        #[asset("field_model")]
        resource_id: i32,
        resource_index: i32,
        duration_or_frame: i32,
        flags: scenario::AnimationFlag,
    );
    #[native(opcode = 0x9c)]
    fn set_actor_animation_flags(
        #[actor("character")] actor_id: i32,
        flags: scenario::AnimationFlag,
    );
    #[native(opcode = 0x9d)]
    fn native_9d(arg0: _) -> _;
    #[native(opcode = 0x9e)]
    fn is_actor_animation_finished(#[actor("character")] actor_id: _) -> _;
    #[native(opcode = 0x9f)]
    fn set_actor_animation_property(
        #[actor("character")] actor_id: i32,
        property: scenario::AnimationProperty,
        value: i32,
    ) -> _;
    #[native(opcode = 0xa0)]
    fn select_camera(camera: scenario::CameraSelector) -> _;
    #[native(opcode = 0xa1)]
    fn set_camera_property(property: scenario::CameraProperty, value: i32) -> _;
    #[native(opcode = 0xa2)]
    fn get_camera_property(property: scenario::CameraProperty) -> _;
    #[native(opcode = 0xa3)]
    fn set_camera_eye(mode: _, x: _, y: _, z: _);
    /// Sets the orbit angles and distance for the active or entry camera.
    #[native(opcode = 0xa4)]
    fn set_camera_orbit(x_degrees: _, y_degrees: _, z_degrees: _, distance: _);
    #[native(opcode = 0xa5)]
    fn set_camera_orbit_angles(x_degrees: _, y_degrees: _, z_degrees: _);
    #[native(opcode = 0xa6)]
    fn set_camera_target_actor(#[actor("character")] actor_id: _);
    /// Adds this offset to the followed actor's position when computing the target.
    #[native(opcode = 0xa7)]
    fn set_camera_target_offset(x: _, y: _, z: _);
    #[native(opcode = 0xa8)]
    fn configure_camera_parameters(
        parameter0: _,
        parameter1: _,
        parameter2: _,
        parameter3: _,
        parameter4: _,
        parameter5: _,
        global_5c: _,
        global_60: _,
    );
    #[native(opcode = 0xa9)]
    fn reset_camera_bounds();
    #[native(opcode = 0xaa, unknown_return)]
    fn native_aa(arg0: _, arg1: _, arg2: _, arg3: _, arg4: _, arg5: _, arg6: _);
    #[native(opcode = 0xab)]
    fn configure_screen_copy(command: scenario::ScreenCopyCommand, depth_hundredths: i32) -> _;
    /// Mode 1 enables exponential-squared perspective fog. Other modes disable it.
    #[native(opcode = 0xac)]
    fn configure_camera_fog(mode: _, start_distance: _, end_distance: _, red: _, green: _, blue: _);
    #[native(opcode = 0xad)]
    fn play_camera_track(
        #[asset("camera")] resource_handle: i32,
        start_mode: scenario::CameraTrackStart,
        repeat_mode: scenario::CameraTrackRepeat,
    );
    #[native(opcode = 0xae)]
    fn configure_camera_track(
        operation: scenario::CameraTrackCommand,
        #[asset("character")] value: i32,
    ) -> _;
    #[native(opcode = 0xaf)]
    fn stop_camera_track();
    #[native(opcode = 0xb0)]
    fn measure_actor_geometry(
        operation: scenario::GeometryQuery,
        #[actor("character")] first_actor_id: i32,
        #[actor("character")] second_actor_id: i32,
    ) -> _;
    #[native(opcode = 0xb1)]
    fn wait_actor_animation_frame(#[actor("character")] actor_id: _, frame: _);
    #[native(opcode = 0xb2)]
    fn set_actor_face(#[actor("character")] actor_id: _, mode: _);
    #[native(opcode = 0xb3)]
    fn set_actor_mouth(#[actor("character")] actor_id: _, behavior: _);
    #[native(opcode = 0xb4)]
    fn find_actor_body_part(
        #[actor("character")] actor_id: i32,
        body_part: scenario::BodyPartId,
    ) -> _;
    #[native(opcode = 0xb5)]
    fn configure_actor_bone_rotation(
        #[actor("character")] actor_id: i32,
        controller_slot: scenario::BoneControllerSlot,
        bone_index: i32,
        rotation_x: i32,
        rotation_z: i32,
        rotation_y: i32,
    );
    #[native(opcode = 0xb6)]
    fn turn_actor_head(
        #[actor("character")] actor_id: _,
        neck_slot: _,
        head_slot: _,
        x: _,
        y: _,
        z: _,
    );
    #[native(opcode = 0xb7)]
    fn attach_actor_to_member(
        #[actor("character")] actor_id: _,
        #[actor("character")] owner_id: _,
        member_index: _,
    );
    #[native(opcode = 0xb8, writes = [])]
    fn read_mapped_input(player: _, mapping: _) -> _;
    #[native(opcode = 0xb9)]
    fn create_scene_actor(
        #[actor("character")] actor_id: _,
        x: _,
        y: _,
        z: _,
        heading: _,
        #[asset("field_model")] resource: _,
        behavior: _,
        speed: _,
    );
    #[native(opcode = 0xba)]
    fn spawn_collision_actor(
        #[actor("character")] actor_id: _,
        x: _,
        y: _,
        z: _,
        heading: _,
        #[asset("field_model")]
        #[asset("character")]
        resource: _,
        behavior: _,
        speed: _,
    );
    #[native(opcode = 0xbb)]
    fn spawn_scenery_actor(
        #[actor("character")] actor_id: _,
        x: _,
        y: _,
        z: _,
        heading: _,
        #[asset("field_model")]
        #[asset("character")]
        resource: _,
        behavior: _,
        speed: _,
    );
    #[native(opcode = 0xbc)]
    fn find_actor_node(#[actor("character")] actor_id: _, name_index: _) -> _;
    /// Reads one of six per-instance native result registers.
    #[native(opcode = 0xbd)]
    fn read_result_register(register: scenario::ResultRegister) -> _;
    #[native(opcode = 0xbe)]
    fn read_actor_offset(
        command: _,
        #[actor("character")] actor: _,
        heading_offset: _,
        distance: _,
        unused: _,
    );
    #[native(opcode = 0xbf)]
    fn create_effect_emitter(
        #[actor("character")] actor: i32,
        x: i32,
        y: i32,
        z: i32,
        #[asset("field_model")] model: i32,
        recipe: scenario::EmitterRecipe,
        priority: i32,
        movement_speed: i32,
        parameter0: i32,
        parameter1: i32,
        parameter2: i32,
        parameter3: i32,
        parameter4: i32,
        parameter5: i32,
        parameter6: i32,
        parameter7: i32,
        parameter8: i32,
        parameter9: i32,
    );
    #[native(opcode = 0xc0)]
    fn configure_battle_control(
        party_slot: battle::BattleControlSlot,
        mode: battle::BattleControlMode,
    ) -> _;
    #[native(opcode = 0xc1)]
    fn configure_actor_attachment(
        #[actor("character")] actor_id: i32,
        controller_slot: scenario::BoneControllerSlot,
        bone_index: i32,
        rotation_x: i32,
        rotation_z: i32,
        rotation_y: i32,
        duration: i32,
    );
    #[native(opcode = 0xc2)]
    fn configure_actor_head_neck(
        #[actor("character")] actor_id: _,
        neck_value: _,
        head_value: _,
        x: _,
        y: _,
        z: _,
        scale: _,
    );
    #[native(opcode = 0xc3)]
    fn configure_actor_bone_translation(
        #[actor("character")] actor_id: i32,
        controller_slot: scenario::BoneControllerSlot,
        bone_index: i32,
        x: i32,
        y: i32,
        z: i32,
        duration: i32,
    );
    #[native(opcode = 0xc4)]
    fn configure_actor_bone_scale(
        #[actor("character")] actor_id: i32,
        controller_slot: scenario::BoneControllerSlot,
        bone_index: i32,
        scale_x_percent: i32,
        scale_y_percent: i32,
        scale_z_percent: i32,
        duration: i32,
    );
    /// Shows or hides a model node. Node index -1 skips the request.
    #[native(opcode = 0xc5)]
    fn set_actor_node_visibility(#[actor("character")] actor_id: _, node_index: _, visible: _);
    #[native(opcode = 0xc6)]
    fn create_enemy_source(
        #[actor("character")] source_actor: _,
        #[actor("character")] enemy_actor: _,
        #[asset("encounter-pool")] encounter_pool_id: _,
        #[asset("arena")] arena: _,
        x: _,
        y: _,
        z: _,
        heading: _,
        normal_speed: _,
        alert_speed: _,
        event: _,
        #[asset("field_model")] resource: _,
        behavior: _,
        random_turns: _,
        chase_on_sight: _,
        radius: _,
        unused_enemy_parameter: _,
        respawn_delay: _,
        spawn_count: _,
        unused_source_parameter_a: _,
        unused_source_parameter_b: _,
    );
    #[native(opcode = 0xc7)]
    fn has_recipe(#[asset("recipe")] recipe_id: recipes::RecipeId) -> _;
    #[native(opcode = 0xc8)]
    fn learn_recipe(#[asset("recipe")] recipe_id: recipes::RecipeId);
    #[native(opcode = 0xc9)]
    fn get_cooking_rank(character_id: characters::CharacterId, recipe_id: recipes::RecipeId) -> _;
    #[native(opcode = 0xca)]
    fn raise_party_member_level(
        #[asset("character")] character_id: characters::CharacterId,
        level: i32,
    );
    #[native(opcode = 0xcb)]
    fn transform_actor_node(
        operation: _,
        #[actor("character")] actor_id: _,
        node: _,
        x: _,
        y: _,
        z: _,
    );
    #[native(opcode = 0xcc)]
    fn read_actor_attachment(#[actor("character")] actor_id: _, bone_index: _);
    #[native(opcode = 0xcd)]
    fn start_battle(
        #[asset("formation")] formation_id: battle::FormationId,
        #[asset("arena")] arena_id: battle::ArenaId,
        defeat_flags: battle::BattleDefeatPolicy,
        #[asset("music")] music_id: i32,
        arg4: i32,
        arg5: i32,
        arg6: i32,
        arg7: i32,
        arg8: i32,
        arg9: i32,
        arg10: i32,
        arg11: i32,
    ) -> battle::BattleOutcome;
    #[native(opcode = 0xce)]
    fn stage_opcode_206(arg1: _, arg0: _, arg2: _, arg3: _, arg4: _, arg5: _, arg6: _) -> _;
    #[native(opcode = 0xcf)]
    fn native_cf(arg0: _, arg1: _) -> _;
    #[native(opcode = 0xd0)]
    fn create_particle(
        #[asset("particle")] sprite: scenario::ParticleRecipe,
        lifetime: i32,
        x: i32,
        y: i32,
        z: i32,
        velocity_x: i32,
        velocity_y: i32,
        velocity_z: i32,
        size: i32,
        alpha: i32,
        fade: i32,
        palette: i32,
        variant: i32,
    ) -> _;
    #[native(opcode = 0xd1)]
    fn set_effect_property(effect_handle: i32, property: scenario::EffectProperty, value: i32)
    -> _;
    #[native(opcode = 0xd2)]
    fn bind_effect_texture(slot: _, #[asset("overlay")] resource: _, image: _);
    #[native(opcode = 0xd3)]
    fn create_effect_object(
        #[asset("particle")] sprite: scenario::ParticleRecipe,
        lifetime: i32,
        x: i32,
        y: i32,
        z: i32,
        direction_x: i32,
        direction_y: i32,
        direction_z: i32,
        speed_percent: i32,
        size: i32,
        alpha: i32,
        fade: i32,
        palette: i32,
        variant: i32,
    ) -> _;
    #[native(opcode = 0xd4)]
    fn native_d4(
        arg0: _,
        arg1: _,
        arg2: _,
        arg3: _,
        arg4: _,
        arg5: _,
        arg6: _,
        arg7: _,
        arg8: _,
        arg9: _,
        arg10: _,
        arg11: _,
        arg12: _,
    ) -> _;
    #[native(opcode = 0xd5)]
    fn native_d5(
        arg0: _,
        arg1: _,
        arg2: _,
        arg3: _,
        arg4: _,
        arg5: _,
        arg6: _,
        arg7: _,
        arg8: _,
        arg9: _,
        arg10: _,
        arg11: _,
        arg12: _,
    ) -> _;
    #[native(opcode = 0xd6)]
    fn spawn_interaction_actor(
        #[actor("character")] actor_id: _,
        x: _,
        y: _,
        z: _,
        heading: _,
        #[asset("field_model")] resource: _,
        behavior: _,
        speed: _,
    );
    #[native(opcode = 0xd7)]
    fn camera_path_command(
        operation: scenario::CameraPathCommand,
        #[asset("character")] x_or_value: i32,
        y_or_value: i32,
        z_or_value: i32,
        timing_or_offset_z: i32,
        auxiliary: i32,
    );
    #[native(opcode = 0xd8)]
    fn reset_field_ticks();
    #[native(opcode = 0xd9)]
    fn get_field_ticks() -> _;
    #[native(opcode = 0xda)]
    fn set_ring_timer(arg0: _);
    #[native(opcode = 0xdb)]
    fn get_ring_timer() -> _;
    #[native(opcode = 0xdc)]
    fn mark_treasure_opened(#[asset("flag")] treasure_flag: treasure::TreasureFlag);
    #[native(opcode = 0xdd)]
    fn create_model_particle(
        #[asset("field_model")] model: _,
        lifetime: _,
        x: _,
        y: _,
        z: _,
        rotation_x: _,
        rotation_y: _,
        rotation_z: _,
        scale_percent: _,
        alpha: _,
        alpha_delta: _,
    ) -> _;
    #[native(opcode = 0xde)]
    fn set_model_particle_property(
        handle: i32,
        property: scenario::ModelParticleProperty,
        value: i32,
    ) -> _;
    #[native(opcode = 0xdf)]
    fn get_item_stack_limit() -> _;
    #[native(opcode = 0xe0, writes = [])]
    fn play_sound(
        #[asset("sound")] sound_id: effects::EffectId,
        pan_offset: i32,
        volume: i32,
        binding_index: i32,
    );
    #[native(opcode = 0xe1)]
    fn configure_sound(binding_index: i32, operation: scenario::SoundSlotOperation, value: i32);
    #[native(opcode = 0xe2)]
    fn play_actor_sound(
        #[actor("character")] actor_id: i32,
        #[asset("sound")] sound_id: effects::EffectId,
        volume: i32,
        radius: i32,
    );
    #[native(opcode = 0xe3)]
    fn reset_scenario_ticks();
    #[native(opcode = 0xe4)]
    fn get_scenario_ticks() -> _;
    #[native(opcode = 0xe5)]
    fn set_field_countdown(ticks: _);
    #[native(opcode = 0xe6)]
    fn get_field_countdown() -> _;
    #[native(opcode = 0xe7)]
    fn configure_battle_rules(rule: scenario::BattleRule, value: i32) -> _;
    #[native(opcode = 0xe8)]
    fn recipe_proficiency(
        #[asset("character")] character_id: characters::CharacterId,
        #[asset("recipe")] recipe_id: recipes::RecipeId,
        amount: i32,
    ) -> _;
    #[native(opcode = 0xe9)]
    fn select_audio_bank(resource_handle: _);
    #[native(opcode = 0xea)]
    fn set_sound_reverb(arg0: _);
    #[native(opcode = 0xeb)]
    fn configure_monster_knowledge(
        #[asset("monster")] monster: monsters::MonsterId,
        flags: i32,
    ) -> _;
    #[native(opcode = 0xec)]
    fn trigger_exists(kind: scenario::TriggerKind, key: i32) -> _;
    #[native(opcode = 0xed)]
    fn get_replay_skit(index: _) -> _;
    #[native(opcode = 0xee, yields)]
    fn preview_skit(#[asset("skit")] skit_id: skits::SkitId);
    #[native(opcode = 0xf0)]
    fn get_skit_ticks() -> _;
    #[native(opcode = 0xf1, writes = [])]
    fn set_portrait_talking(#[actor] portrait_id: i32, mode: skits::PortraitTalkMode);
    #[native(opcode = 0xf2, unknown_return)]
    fn discard_argument(value: _);
    #[native(opcode = 0xf3, unknown_return, yields)]
    fn wait_skit_ticks(tick: _);
    #[native(opcode = 0xf4)]
    fn set_skit_subtitle(#[actor] portrait_id: _, unused: _, message: _);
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
