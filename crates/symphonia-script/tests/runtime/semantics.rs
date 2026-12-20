use symphonia_script::{
    NativeCall,
    semantics::{self, NativeProcedure, OperatorForm},
};

#[test]
fn recovered_calculator_table_is_complete() {
    let specs = (0..=u8::MAX).filter_map(semantics::calculator);
    assert_eq!(specs.count(), 39);
    let op = |code| semantics::calculator(code).unwrap();
    assert_eq!(op(0x10).symbol, "=");
    assert_eq!(op(0x19).form, OperatorForm::CompoundAssignment);
    assert_eq!(op(0x39).form, OperatorForm::Binary);
    assert!(semantics::calculator(0x30).is_none());
    let bitwise_or = semantics::calculator_by_name("bitwise_or").unwrap();
    assert_eq!(bitwise_or.opcode, 0x37);
}

#[test]
fn retail_native_catalogue_matches_the_original_dispatch_table() {
    assert_eq!(NativeProcedure::iter().count(), 237);
    let expected = (1_u8..=0xF4).filter(|opcode| !matches!(*opcode, 0x05..=0x09 | 0x5B | 0xEF));
    assert!(NativeProcedure::iter().map(|call| call.opcode).eq(expected));
    for gap in [0x05, 0xef] {
        assert!(NativeProcedure::get(gap).is_none());
    }
    let call = |opcode| NativeProcedure::get(opcode).unwrap();
    assert!(call(1).control_flow);
    assert_eq!(call(0xc6).arguments.len(), 21);
    assert_eq!(call(0x40).arguments.len(), 5);
    let camera = call(0xd7);
    assert_eq!(camera.name, "camera_path_command");
    assert_eq!(camera.arguments[0].name, "operation");
    assert_eq!(
        NativeProcedure::get_by_name(camera.name).unwrap().opcode,
        0xd7
    );
    assert_eq!(call(0xe1).name, "configure_sound");
}

#[test]
fn vm_constant_catalog_is_valid_and_complete_at_the_encoding_layer() {
    let constants: serde_json::Value =
        serde_json::from_str(symphonia_script::GQSEAF_VM_CONSTANTS).unwrap();
    assert_eq!(constants["calculator"].as_array().unwrap().len(), 39);
    assert_eq!(constants["limits"]["argument_stack"], 64);
    assert!(
        constants["yield_commands"]
            .as_array()
            .unwrap()
            .iter()
            .any(|entry| entry["value"] == 21 && entry["returns_value"] == true)
    );
}

#[test]
fn native_ids_cover_the_catalog_without_interpreter_control_flow() {
    assert_eq!(std::mem::size_of::<NativeCall>(), 1);
    for opcode in 0..=u8::MAX {
        let expected = NativeProcedure::get(opcode).filter(|entry| !entry.control_flow);
        let call = NativeCall::try_from(opcode).ok();
        assert_eq!(call.map(u8::from), expected.map(|entry| entry.opcode));
    }
    assert_eq!(
        NativeCall::ALL.len(),
        NativeProcedure::iter()
            .filter(|entry| !entry.control_flow)
            .count()
    );
    assert_eq!(u8::from(NativeCall::ChangeField), 0x40);
    assert_eq!(u8::from(NativeCall::PlaySound), 0xe0);
}

#[test]
fn recovered_native_names_keep_the_original_stack_contracts() {
    use NativeCall::*;
    for (call, opcode, name, arity) in [
        (ReplacePartyMember, 0x26, "replace_party_member", 2),
        (StartBattleSimple, 0x37, "start_battle_simple", 3),
        (PlaySoundFullVolume, 0x55, "play_sound_full_volume", 2),
        (AdjustOverlimit, 0x76, "adjust_overlimit", 2),
        (OpenRenameMenu, 0x91, "open_rename_menu", 1),
        (FieldSystem, 0x92, "field_system", 2),
        (IsScriptResourceReady, 0x99, "is_script_resource_ready", 1),
        (SetCameraOrbitAngles, 0xa5, "set_camera_orbit_angles", 3),
        (GetCookingRank, 0xc9, "get_cooking_rank", 2),
        (GetSkitTicks, 0xf0, "get_skit_ticks", 0),
        (WaitSkitTicks, 0xf3, "wait_skit_ticks", 1),
    ] {
        assert_eq!(u8::from(call), opcode);
        let definition = NativeProcedure::get_by_name(name).unwrap();
        assert_eq!(definition.opcode, opcode);
        assert_eq!(definition.arguments.len(), arity);
    }
    let cooking = NativeProcedure::get(0xc9).unwrap();
    let names: Vec<_> = cooking
        .arguments
        .iter()
        .map(|operand| operand.name)
        .collect();
    assert_eq!(names, ["character_id", "recipe_id"]);
    assert_eq!(cooking.returns_value, Some(true));
    assert!(NativeProcedure::get(0x91).unwrap().yields);
    assert!(NativeProcedure::get(0xf3).unwrap().yields);
}
