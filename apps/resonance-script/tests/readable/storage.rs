use crate::*;

#[test]
fn globals_stop_at_the_field_local_memory_boundary() {
    assert_eq!(
        compile_body("result = globals[239];"),
        compile_body("result = memory::i32[0x03fc];")
    );
    for index in [-1, 240, 255] {
        let input = source(&format!("result = globals[{index}];"));
        assert!(scenario::compile("global", &input, definitions()).is_err());
    }
    render_body(Field, "result = memory::i32[0x0400];")
        .shows(&["memory::i32[0x0400]"])
        .omits(&["globals["]);
}

#[test]
fn asgard_leader_miswrite_alias_preserves_wrong_addresses_and_exact_scene_scope() {
    let bytes = compile_body(
        "if ((memory::i32[0x082c] % 2)) {
            native::set_event_bit(u16(172));
        } else {
            native::clear_event_bit(170);
        }
        result = native::test_event_bit(171);",
    );
    let result = render(FieldScene(214), &bytes).shows(&[
        "u16(story::Field0214Flag::LeaderLowBitSaveMiswrite)",
        "clear_event_bit(bit: story::Field0214Flag::RestoredFieldLeaderBit2)",
        "memory::i32[0x082C] % 2",
    ]);
    assert!(
        result
            .domain("story::Field0214Flag")
            .any(|id| id.value == 172 && id.native == "set_event_bit" && id.symbolic)
    );

    for context in [FieldScene(215), World, Unspecified] {
        let result = render(context, &bytes).omits(&["LeaderLowBitSaveMiswrite"]);
        if context == World {
            assert!(
                result
                    .source
                    .contains("story::WorldFlag::Exploration12Caravan0247TransferMarked")
            );
        } else {
            result.identity("story::StoryFlag", 172, false);
        }
        if context == FieldScene(215) {
            assert!(
                result
                    .source
                    .contains("story::Field0215Flag::RestoredFieldLeaderBit1")
            );
        }
    }

    let renamed = ModuleEdits::default().replace_members(
        "std::story",
        &[(
            "LeaderLowBitSaveMiswrite = 172",
            "OriginalSaveBugForMod = 172",
        )],
    );
    render_with(FieldScene(214), &bytes, &renamed)
        .shows(&["story::Field0214Flag::OriginalSaveBugForMod"]);
}

#[test]
fn retained_field_story_stages_override_only_declared_values_in_the_selected_scene() {
    let bytes = compile_body(
        "result = (globals[story::GlobalId::Story] = 1601000);
        if ((globals[story::GlobalId::Story] == (1600000 + 2000))) { result = 0; }
        if ((1603000 <= globals[story::GlobalId::Story])) { result = 0; }
        result = (globals[story::GlobalId::Story] = 903000);
        result = (globals[story::GlobalId::ColetteAngelProgress] = 1601000);
        result = (globals[story::GlobalId::Story] += 1601000);
        result = (memory::i32[0x0810] = 1601000);",
    );
    for field in [370, 371] {
        let domain = format!("story::Field{field:04}StoryStage");
        let result = render(FieldScene(field), &bytes)
            .shows(&[
                &format!("{domain}::DirkFoundAlive"),
                &format!("{domain}::GenisKeyCrestRepairNightAgreed"),
                &format!("{domain}::GenisKeyCrestFittedAndDepartureComplete"),
                &format!("encoded({domain}::GenisKeyCrestRepairNightAgreed, 1600000 + 2000)"),
                "story::StoryStage::IseliaExile",
                "ColetteAngelProgress] = 1601000",
                "Story] += 1601000",
                "memory::i32[0x0810] = 1601000",
            ])
            .omits(&["PalmacostaFirstArrivalComplete"]);
        assert!(result.ids().any(|id| id.native == "memory::constant32"
            && id.domain == domain
            && id.value == 1601000
            && id.symbolic));
    }
    for context in [Unspecified, Field, FieldScene(55), World, Battle, Skit] {
        render(context, &bytes)
            .shows(&[
                "story::StoryStage::PalmacostaFirstArrivalComplete",
                "story::StoryStage::PalmaPotionReplacementAgreed",
            ])
            .omits(&["DirkFoundAlive"]);
    }
}

#[test]
fn unused_global_stage_writes_keep_their_original_pc_and_scoped_name() {
    let bytes = binary::assemble(
        ".code_base 4\n.word 4\n.word 0\n.word 0\n.word 0\nend\nload.s32 64\npush.s32 1601000\ncalc 0x10\ncalc 0\nret\n",
    ).unwrap();
    assert!(Program::decode(&bytes).unwrap().instruction(1).is_none());
    let (load, diagnostics) = binary::decode_at(&bytes, 1).unwrap();
    assert!(diagnostics.is_empty() && !load.encoding.is_raw());
    assert_eq!(load.encoding.mnemonic, "load.s32");
    assert_eq!(load.operand, 64);
    let result =
        render(FieldScene(370), &bytes).shows(&["story::Field0370StoryStage::DirkFoundAlive"]);
    assert!(result.ids().any(|id| id.pc == 1
        && id.native == "memory::constant32"
        && id.parameter == "0x40/0x10"
        && id.domain == "story::Field0370StoryStage"
        && id.value == 1601000
        && id.symbolic));
}

#[test]
fn main_story_reader_bounds_preserve_inclusive_timer_overlap() {
    let result = render_body(Unspecified, "result = (globals[story::GlobalId::Story] < 20000000);
        result = (globals[story::GlobalId::Story] <= 20000000);
        if ((globals[story::GlobalId::Story] >= 20000000) && (globals[story::GlobalId::Story] < 21306000)) { result = 1; }
        result = (globals[story::GlobalId::Story] >= 21306000);
        result = (globals[story::GlobalId::Story] < (19999999 + 1));
        result = (globals[story::GlobalId::Story] <= 12400000);
        result = (globals[story::GlobalId::ColetteAngelProgress] = 20000000);
        result = (memory::i32[0x0810] = 21306000);").shows(&[
            "Story] < story::StoryStage::LightPactEraBoundary",
            "Story] <= story::StoryStage::LightPactEraBoundary",
            "Story] >= story::StoryStage::LightPactEraBoundary",
            "Story] < story::StoryStage::RuneCrestMaterialsSynopsisBoundary",
            "Story] >= story::StoryStage::RuneCrestMaterialsSynopsisBoundary",
            "encoded(story::StoryStage::LightPactEraBoundary, 19999999 + 1)",
            "Story] <= story::StoryStage::FlyingDragonWorldVisibilityUpperBound",
            "ColetteAngelProgress] = 20000000",
            "memory::i32[0x0810] = 21306000",
        ]);
    for (value, operator) in [
        (20000000, "0x25"),
        (20000000, "0x22"),
        (20000000, "0x23"),
        (21306000, "0x25"),
        (21306000, "0x23"),
    ] {
        assert!(
            result
                .domain("story::StoryStage")
                .any(|id| id.value == value
                    && id.parameter == format!("0x40/{operator}")
                    && id.symbolic)
        );
    }
}

#[test]
fn named_global_counters_coordinates_and_indexed_status_keep_scalar_operations() {
    let result = render_body(
        Unspecified,
        "result = (memory::i32[0x0100] = (memory::i32[0x0100] + 1));
             result = (memory::i32[0x0100] == 3);
             result = (memory::i32[0x0104] = -525); result = (memory::i32[0x0108] = 225);
             result = (memory::i32[0x010C] = memory::i32[0x0104] + 150);
             result = (memory::i32[0x0110] = memory::i32[0x0108]);
             result = (memory::i32[0x0114] = memory::i32[0x010C]);
             result = (memory::i32[0x0118] = memory::i32[0x0110]);
             result = (memory::i32[0x011C] = memory::i32[0x0114]);
             result = (memory::i32[0x0120] = memory::i32[0x0118]);
             result = (memory::i32[0x0138] |= (1 << memory::i32[0x0828]));
             result = (memory::i32[0x0138] = 0);
             result = ((memory::i32[0x0054])[memory::i32[0x0828]] = s32(36000));
             result = ((memory::i32[0x0054])[memory::i32[0x0828]] > 1);
             result = (memory::i16[0x0100] == 3);
             result = (memory::i16[0x0134])++; result = (memory::i16[0x0136] = 15);",
    )
    .shows(&[
        "SeveredManaLinkCount] = globals[story::GlobalId::SeveredManaLinkCount] + 1",
        "SeveredManaLinkCount] == 3",
        "TowerOfManaLightPuzzle0X] = -525",
        "TowerOfManaLightPuzzle0Y] = 225",
        "TowerOfManaLightPuzzle1X] = globals[story::GlobalId::TowerOfManaLightPuzzle0X] + 150",
        "TowerOfManaLightPuzzle1Y] = globals[story::GlobalId::TowerOfManaLightPuzzle0Y]",
        "TowerOfManaLightPuzzle2X] = globals[story::GlobalId::TowerOfManaLightPuzzle1X]",
        "TowerOfManaLightPuzzle2Y] = globals[story::GlobalId::TowerOfManaLightPuzzle1Y]",
        "TowerOfManaLightPuzzle3X] = globals[story::GlobalId::TowerOfManaLightPuzzle2X]",
        "TowerOfManaLightPuzzle3Y] = globals[story::GlobalId::TowerOfManaLightPuzzle2Y]",
        "PalmacostaOrienteeringCheckpointMask] |= 1 << memory::i32[0x0828]",
        "PalmacostaOrienteeringCheckpointMask] = 0",
        "globals[story::GlobalId::KatzExpeditionStatusBase][memory::i32[0x0828]] = s32(36000)",
        "globals[story::GlobalId::KatzExpeditionStatusBase][memory::i32[0x0828]] > 1",
        "memory::i16[0x0100] == 3",
        "memory::i16[story::HalfwordOffset::PalmacostaOrienteeringCheckpointCount]++",
        "memory::i16[story::HalfwordOffset::PalmacostaOrienteeringCurrentCheckpoint] = 15",
    ]);
    assert!(result.ids().all(|id| !matches!(
        id.native.as_str(),
        "memory::constant32" | "memory::snapshot32"
    )));
}

#[test]
fn narrow_address_names_preserve_signed_widths_indices_and_scalar_values() {
    let bytes = compile_body(
        "result = (memory::i8[0x0150] = -1); result = (memory::i8[0x0154] = s32(300));
         result = (memory::i8[0x0158] = memory::i8[0x0150]);
         result = ((memory::i8[0x00A4])[memory::i32[0x0810]] |= 128);
         result = ((memory::i8[0x0180])[memory::i32[0x0810]] = 0);
         result = (memory::i16[0x0134])++; result = (memory::i16[0x0136] = 15);
         result = (memory::i16[0x0146] = 8);
         result = (memory::i16[0x0150] = 2); result = (memory::i8[0x0134] = 3);
         result = (memory::i32[0x0150] = 4); result = (memory::i32[0x0134] = 5);
         result = 336; result = 308;",
    );
    let result = render(Unspecified, &bytes).shows(&[
            "memory::i8[story::ByteOffset::SavedFormation0] = -1",
            "memory::i8[story::ByteOffset::SavedFormation4] = s32(300)",
            "memory::i8[story::ByteOffset::SavedFieldLeader] = memory::i8[story::ByteOffset::SavedFormation0]",
            "memory::i8[story::ByteOffset::KatzExpeditionResultBase][memory::i32[0x0810]] |= 128",
            "memory::i8[story::ByteOffset::SecondarySavedFormationBase][memory::i32[0x0810]] = 0",
            "memory::i16[story::HalfwordOffset::PalmacostaOrienteeringCheckpointCount]++",
            "memory::i16[story::HalfwordOffset::PalmacostaOrienteeringCurrentCheckpoint] = 15",
            "memory::i16[story::HalfwordOffset::HeimdallCompanionActor] = 8",
            "memory::i16[0x0150] = 2",
            "memory::i8[0x0134] = 3",
            "memory::i32[0x0150] = 4",
            "memory::i32[0x0134] = 5",
            "result = 336;",
            "result = 308;",
        ]);
    assert!(result.ids().all(|id| !id.native.starts_with("memory::")));

    let mut modules = ModuleEdits::default();
    modules.remove_enums("std::story", &["ByteOffset", "HalfwordOffset"]);
    modules
        .edit("std::story")
        .push_str("\npub enum ArbitraryAddress { SameByte = 336, SameHalf = 308 }\n");
    let selected = modules.definitions();
    let raw = render_with(Unspecified, &bytes, &selected)
        .shows(&["memory::i8[0x0150] = -1", "memory::i16[0x0134]++"]);
    assert!(!raw.source.contains("ByteOffset::") && !raw.source.contains("HalfwordOffset::"));
    assert!(!raw.source.contains("ArbitraryAddress::"));
}

#[test]
fn narrow_offsets_follow_mod_definitions_and_keep_partial_write_snapshot_invalidation() {
    let bytes = compile_body(
        "result = (memory::i8[0x0150] = 1); result = (memory::i16[0x0134] = 2);
         result = (memory::i32[0x0810] = memory::i32[0x0128]);
         goto before; before: result = (memory::i32[0x0810] == 3000);
         result = (memory::i8[0x0813] = 0);
         goto after; after: result = (memory::i32[0x0810] == 3000);",
    );
    let mut modules = ModuleEdits::default();
    let story = modules.edit("std::story");
    *story = story
        .replace("SavedFormation0 = 336", "ModPartyByte = 336")
        .replace(
            "PalmacostaOrienteeringCheckpointCount = 308",
            "ModCheckpointCount = 308",
        )
        .replace(
            "pub enum ByteOffset {",
            "pub enum ByteOffset { ModSnapshotHighByte = 2067,",
        );
    let selected = modules.definitions();
    let result = render_with(Unspecified, &bytes, &selected)
        .shows(&[
            "memory::i8[story::ByteOffset::ModPartyByte] = 1",
            "memory::i16[story::HalfwordOffset::ModCheckpointCount] = 2",
            "memory::i8[story::ByteOffset::ModSnapshotHighByte] = 0",
            "memory::i32[0x0810] == story::KateRescueStage::ColiseumRescueRegistrationAccepted",
            "memory::i32[0x0810] == 3000",
        ])
        .omits(&[
            "ByteOffset::SavedFormation0",
            "HalfwordOffset::PalmacostaOrienteeringCheckpointCount",
        ]);
    assert_eq!(
        result
            .origin("memory::snapshot32")
            .filter(|id| id.symbolic)
            .count(),
        1
    );
}

#[test]
fn portrait_input_ids_stay_named_while_returned_handle_comparisons_stay_scalar() {
    let result = render_body(Battle, "result = (native::load_portrait(851968) == 851968);
         result = (native::load_portrait(851968) == -131072);
         result = (memory::i32[0x019C] = native::load_portrait(851968));
         result = (memory::i32[0x019C] == 851968);
         result = (memory::i32[0x0308] = s32(0));
         result = (memory::i32[0x030C] = 1000); result = (memory::i32[0x0310] = 4000);
         result = native::configure_battle_camera(2, memory::i32[0x0308], memory::i32[0x030C], memory::i32[0x0310], 0, 0, 0);").shows(&[
            "native::load_portrait(resource_id: skits::PortraitId::LloydNeutral) == 851968",
            "native::load_portrait(resource_id: skits::PortraitId::LloydNeutral) == -131072",
            "TestSkitLloydNeutralHandle] = native::load_portrait(resource_id: skits::PortraitId::LloydNeutral)",
            "TestSkitLloydNeutralHandle] == 851968",
            "BattleCameraEyeX] = s32(0)",
            "BattleCameraEyeY] = 1000",
            "BattleCameraEyeZ] = 4000",
            "battle::BattleCameraCommand::SetPose",
        ]);
    result.count("skits::PortraitId", 3);
    assert!(
        result
            .domain("skits::PortraitId")
            .all(|id| id.native == "load_portrait" && id.parameter == "resource_id")
    );

    assert_eq!(
        symphonia_script::semantics::NativeProcedure::get(0x58)
            .unwrap()
            .result_type,
        None
    );
}
