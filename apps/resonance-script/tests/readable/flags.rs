use crate::*;

fn bank_clear_body(base: i32) -> String {
    (0..50)
        .map(|slot| {
            let value = base + slot;
            let argument = match slot % 3 {
                0 => value.to_string(),
                1 => format!("u16({value})"),
                _ => format!("s32({value})"),
            };
            format!("native::clear_event_bit({argument});\n")
        })
        .collect()
}

#[test]
fn complete_bank_resets_name_storage_slots_and_preserve_every_call_and_width() {
    for base in [150, 1700, 1800] {
        let name = format!("story::StoryFlagBase::WorldResetSceneBank{base}");
        let result = render_body(FieldScene(33), &bank_clear_body(base))
            .shows(&[
                &format!("flag_slot({name}, 0)"),
                &format!("u16(flag_slot({name}, 1))"),
                &format!("s32(flag_slot({name}, 2))"),
            ])
            .omits(&["StairTransferPending"]);
        result.occurrences("native::clear_event_bit(", 50);
        assert_eq!(result.identities.len(), 50);
        for (slot, id) in result.ids().enumerate() {
            assert_eq!(id.native, "bank_reset::clear_event_bit");
            assert_eq!(id.parameter, format!("bit[{slot}]"));
            assert_eq!(id.domain, "story::StoryFlagBase");
            assert_eq!(id.value, base);
            assert!(id.symbolic);
        }
        assert_eq!(
            symphonia_script_compiler::format("reset", &result.formatted).unwrap(),
            result.formatted
        );
    }
}

#[test]
fn flag_slot_is_a_checked_single_literal_constructor() {
    let annotated = source(
        "native::clear_event_bit(flag_slot(story::StoryFlagBase::WorldResetSceneBank150, 3));
         result = u16(flag_slot(1700, 49)); result = s32(flag_slot(1800, 0));",
    );
    let literal = source("native::clear_event_bit(153); result = u16(1749); result = s32(1800);");
    assert_eq!(
        scenario::compile("slot", &annotated, definitions()).unwrap(),
        scenario::compile("slot", &literal, definitions()).unwrap()
    );
    reject_expressions(&[
        "flag_slot(-1, 0)",
        "flag_slot(150, -1)",
        "flag_slot(2147483647, 1)",
        "flag_slot(9223372036854775807, 1)",
        "flag_slot(150, memory::i32[0x0810])",
        "flag_slot(150, native::get_item_count(1))",
        "flag_slot(150, (1 + 2))",
        "s8(flag_slot(150, 0))",
        "u16(flag_slot(65535, 1))",
    ]);
}

#[test]
fn incomplete_or_interrupted_clears_do_not_establish_whole_bank_resets() {
    let full = bank_clear_body(150);
    let interrupt =
        |replacement: &str| full.replace("native::clear_event_bit(u16(151));", replacement);
    for body in [
        full.replace("native::clear_event_bit(u16(199));", ""),
        interrupt("native::clear_event_bit(152);"),
        interrupt("native::set_event_bit(151);"),
        interrupt("native::clear_event_bit(memory::i32[0x0810]);"),
        interrupt("result = 0; native::clear_event_bit(151);"),
        format!(
            "goto interior; {}",
            interrupt("interior: native::clear_event_bit(151);")
        ),
        bank_clear_body(623),
    ] {
        let result = render_body(Unspecified, &body).omits(&["flag_slot("]);
        assert!(!result.ids().any(|id| id.native.starts_with("bank_reset::")));
    }
    render_body(Unspecified, &format!("goto reset; reset: {full}")).shows(&["flag_slot("]);
}

#[test]
fn reset_bank_annotations_require_the_supplied_base_definitions() {
    let bytes = compile_body(&bank_clear_body(150));
    let mut sources = ModuleEdits::default();
    let story = sources.edit("std::story");
    story.replace_range(
        enum_declaration(story, "StoryFlagBase"),
        "pub enum Unrelated { SameValue = 150 }",
    );
    render_with(Unspecified, &bytes, &sources.definitions()).omits(&["flag_slot("]);
    sources
        .edit("std::story")
        .push_str("\npub enum StoryFlagBase { ModSceneBank = 150 }\n");
    render_with(Unspecified, &bytes, &sources.definitions())
        .shows(&["flag_slot(story::StoryFlagBase::ModSceneBank, 49)"]);
}

#[test]
fn world_and_field_flags_give_the_same_bit_distinct_scoped_names() {
    let bytes = compile_body(
        "native::set_event_bit(u16(1749));
            result = native::test_event_bit((1740 + 9));
            native::clear_event_bit(1749);
            result = (memory::i32[0x0810] = s32(1749));
            result = native::test_event_bit(memory::i32[0x0810]);
            native::set_event_bit((1749 + memory::i32[0x0820]));
            result = native::get_item_count(1749);",
    );

    for (context, domain, name) in [
        (World, "story::WorldFlag", "TrietEntranceArrivalPending"),
        (
            FieldScene(485),
            "story::Field0485Flag",
            "WorldEntranceArrivalPending",
        ),
        (
            FieldScene(530),
            "story::Field0530Flag",
            "RouteVia0129Selected",
        ),
    ] {
        let symbol = format!("{domain}::{name}");
        let result = render(context, &bytes).shows(&[
            &format!("u16({symbol})"),
            &format!("encoded({symbol}, 1740 + 9)"),
            &format!("memory::i32[0x0810] = s32({symbol})"),
            "bit: 1749 + memory::i32[0x0820]",
            "get_item_count(item_id: 1749)",
        ]);
        result.count(domain, 4);
        assert!(
            result
                .domain(domain)
                .all(|id| id.value == 1749 && id.symbolic)
        );
    }
    for context in [Unspecified, Field, Battle, Skit, FieldScene(33)] {
        render(context, &bytes)
            .shows(&["set_event_bit(bit: u16(1749))"])
            .omits(&["TrietEntranceArrivalPending", "RouteVia0129Selected"]);
    }
}

#[test]
fn scene_paths_select_only_explicit_four_digit_field_directories() {
    use std::path::Path;
    for (path, expected) in [
        (
            "local/assets/fields/asgard-0033/scripts/scenario.sym",
            FieldScene(33),
        ),
        ("fields/field-0309/scripts/scenario.ssb", FieldScene(309)),
        ("fields/unknown/scripts/scenario.sym", Field),
        ("fields/asgard-33/scripts/scenario.sym", Field),
        ("fields/asgard-00033/scripts/scenario.sym", Field),
        ("fields/-0033/scripts/scenario.sym", Field),
        ("fields/asgard-00x3/scripts/scenario.sym", Field),
        ("world/scripts/scenario.sym", World),
        ("battle/events/asgard-0033/scenario.sym", Battle),
        ("skits/asgard-0033.sym", Skit),
        (
            "/tmp/world/cooked/fields/asgard-0033/scripts/scenario.sym",
            FieldScene(33),
        ),
        ("/tmp/fields/cooked/world/scripts/scenario.sym", World),
        ("fields/world/scripts/scenario.sym", Field),
        ("fields/fields/scripts/scenario.sym", Field),
        (
            "/tmp/skits/fields/asgard-0033/scripts/scenario.sym",
            FieldScene(33),
        ),
        ("skits/battle/scenario.sym", Skit),
        ("skits/fields/scenario.sym", Skit),
        ("asgard-0033/scenario.sym", Unspecified),
    ] {
        assert_eq!(Context::from_path(Path::new(path)), expected, "{path}");
    }
}

#[test]
fn nested_flag_family_offsets_preserve_structure_and_field_banks() {
    let bytes = compile_body(
        "native::set_event_bit(((s32(150) + (memory::i32[0x0810] * 3)) + 1));
        native::clear_event_bit((2 + ((memory::i32[0x0810] * 3) + u16(150))));
        result = native::test_event_bit(((150 + (memory::i32[0x0810] * 3)) + (1 + 1)));
        native::set_event_bit((((100 + 50) + (memory::i32[0x0810] * 3)) + 2));
        native::set_event_bit((((150 + memory::i32[0x0810]) + 1) + 2));
        native::set_event_bit((1 + ((150 + memory::i32[0x0810]) + 2)));
        native::set_event_bit(((150 + memory::i32[0x0810]) - 1));
        native::set_event_bit(((150 + memory::i32[0x0810]) * 2));
        native::set_event_bit(((150 + memory::i32[0x0810]) + memory::i32[0x0814]));
        result = native::get_item_count(((150 + memory::i32[0x0810]) + 1));
        result = ((150 + memory::i32[0x0810]) + 1);
        native::set_event_bit(((623 + memory::i32[0x0810]) + 1));",
    );
    for context in [
        FieldScene(193),
        FieldScene(211),
        FieldScene(362),
        FieldScene(138),
        Field,
        World,
        Battle,
        Skit,
        Unspecified,
    ] {
        let base = match context {
            FieldScene(field @ (193 | 211 | 362)) => {
                format!("story::Field{field:04}FlagBase::PartyAssignmentBank")
            }
            _ => "story::StoryFlagBase::WorldResetSceneBank150".into(),
        };
        let result = render(context, &bytes).shows(&[
            &format!("s32({base}) + memory::i32[0x0810] * 3 + 1"),
            &format!("2 + (memory::i32[0x0810] * 3 + u16({base}))"),
            &format!("{base} + memory::i32[0x0810] * 3 + (1 + 1)"),
            &format!("encoded({base}, 100 + 50) + memory::i32[0x0810] * 3 + 2"),
            &format!("{base} + memory::i32[0x0810] + 1 + 2"),
            &format!("1 + ({base} + memory::i32[0x0810] + 2)"),
            "bit: 150 + memory::i32[0x0810] - 1",
            "bit: (150 + memory::i32[0x0810]) * 2",
            "bit: 150 + memory::i32[0x0810] + memory::i32[0x0814]",
            "get_item_count(item_id: 150 + memory::i32[0x0810] + 1)",
            "result = 150 + memory::i32[0x0810] + 1;",
            "story::StoryFlagBase::TempleOfDarknessGatheredShadows + memory::i32[0x0810] + 1",
        ]);
        result.occurrences(&base, 6);
        assert_eq!(
            result
                .ids()
                .filter(|id| id.native.starts_with("indexed::") && id.value == 150)
                .count(),
            6
        );
    }
}

#[test]
fn nested_flag_banks_follow_selected_members_fallback_and_outer_precedence() {
    let bytes = compile_body("native::set_event_bit(((150 + memory::i32[0x0810]) + 1));");
    let story = &STANDARD_MODULES["std::story"];
    let field = &story[enum_declaration(story, "Field0211FlagBase")];
    let rename =
        |member: &str| story.replace(field, &field.replace("PartyAssignmentBank = 150", member));
    let missing = story.replace(field, "");
    let mut missing_all = missing.clone();
    missing_all.replace_range(enum_declaration(&missing_all, "StoryFlagBase"), "");
    let outer =
        format!("{missing}\npub enum Field0211FlagBase {{ CustomBank = 150, OuterBase = 1 }}\n");

    let fallback = "bit: story::StoryFlagBase::WorldResetSceneBank150 + memory::i32[0x0810] + 1";
    let mut modules = ModuleEdits::default();
    for (story, expected) in [
        (
            rename("CustomBank = 150"),
            "bit: story::Field0211FlagBase::CustomBank + memory::i32[0x0810] + 1",
        ),
        (rename("CustomBank = 151"), fallback),
        (missing, fallback),
        (missing_all, "bit: 150 + memory::i32[0x0810] + 1"),
        (
            outer,
            "bit: 150 + memory::i32[0x0810] + story::Field0211FlagBase::OuterBase",
        ),
    ] {
        *modules.edit("std::story") = story;
        render_with(FieldScene(211), &bytes, &modules.definitions()).shows(&[expected]);
    }
}

#[test]
fn scoped_indexed_flag_families_keep_field_context_and_arithmetic() {
    let bytes = compile_body(
        "native::set_event_bit((s32(164) + memory::i32[0x0810]));
        result = native::test_event_bit((memory::i32[0x0810] + u16(164)));
        native::clear_event_bit(((160 + 4) + memory::i32[0x0810]));
        native::set_event_bit((164 - memory::i32[0x0810]));
        native::set_event_bit((164 * memory::i32[0x0810]));
        native::set_event_bit(164); native::set_event_bit((164 + 1));
        result = native::get_item_count((164 + memory::i32[0x0810]));
        result = (164 + memory::i32[0x0810]);
        native::set_event_bit((623 + memory::i32[0x0810]));",
    );
    for context in [
        FieldScene(130),
        FieldScene(135),
        FieldScene(138),
        Field,
        World,
        Battle,
        Skit,
        Unspecified,
    ] {
        let result = render(context, &bytes).shows(&[
            "bit: 164 - memory::i32[0x0810]",
            "bit: 164 * memory::i32[0x0810]",
            "get_item_count(item_id: 164 + memory::i32[0x0810])",
            "result = 164 + memory::i32[0x0810];",
            "story::StoryFlagBase::TempleOfDarknessGatheredShadows",
        ]);
        let uses: Vec<_> = result
            .ids()
            .filter(|id| id.domain.ends_with("FlagBase") && id.value == 164)
            .collect();
        if let FieldScene(field @ (130 | 135)) = context {
            assert_eq!(uses.len(), 3);
            let base = format!("story::Field{field:04}FlagBase::BlockTransferPending");
            assert_contains_all(
                &result.source,
                &[
                    &format!("s32({base}) + memory::i32[0x0810]"),
                    &format!("memory::i32[0x0810] + u16({base})"),
                    &format!("encoded({base}, 160 + 4) + memory::i32[0x0810]"),
                ],
            );
            assert!(
                uses.iter()
                    .all(|id| id.symbolic && id.native.starts_with("indexed::"))
            );
        } else {
            assert!(uses.is_empty());
            assert!(!result.source.contains("BlockTransferPending"));
        }
    }
}

#[test]
fn bound_before_is_one_constant_push_with_checked_signed_arithmetic() {
    let text = source(
        "result = bound_before(1000);
        result = s32(bound_before(1000));
        result = s8(bound_before(-127));
        result = bound_before(0);
        result = bound_before(-2147483647);
        result = bound_before(2147483647);
        result = encoded(bound_before(1000), (500 + 499));",
    );
    let reference = source(
        "result = 999;
        result = s32(999);
        result = s8(-128);
        result = -1;
        result = -2147483648;
        result = 2147483646;
        result = (500 + 499);",
    );
    let bytes = scenario::compile("bounds", &text, definitions()).unwrap();
    assert_eq!(
        bytes,
        scenario::compile("reference", &reference, definitions()).unwrap()
    );
    let formatted = symphonia_script_compiler::format("bounds", &text).unwrap();
    assert_eq!(
        scenario::compile("bounds", &formatted, definitions()).unwrap(),
        bytes
    );
    reject_expressions(&[
        "bound_before(-2147483648)",
        "bound_before(2147483648)",
        "bound_before(-2147483649)",
        "bound_before(native::get_item_count(1))",
        "bound_before(memory::i32[0])",
        "bound_before(1 + 1)",
        "bound_before(1, 2)",
        "bound_before()",
    ]);
}

#[test]
fn bound_before_names_only_stage_upper_bounds_and_preserves_snapshot_reads() {
    let result = render_body(Unspecified, "result = (globals[story::GlobalId::Story] <= s32(12802999));
        result = (12802999 >= globals[story::GlobalId::Story]);
        result = (globals[story::GlobalId::Story] < 12802999);
        result = (globals[story::GlobalId::Story] == 12802999);
        result = (globals[story::GlobalId::Story] = 12802999);
        result = (memory::i32[0x0810] = globals[story::GlobalId::Story]);
        goto check; check:
        result = (memory::i32[0x0810] <= 12802999);
        result = (memory::i32[0x0810] <= (12802000 + 999));
        result = (memory::i32[0x0814] <= 12802999);
        result = (globals[story::GlobalId::ColetteAngelProgress] <= 12802999);
        result = (globals[story::GlobalId::ColetteAngelProgress] <= 300);").shows(&[
            "Story] <= bound_before(story::StoryStage::RaineSearchWithMithosAgreed)",
            "bound_before(story::StoryStage::RaineSearchWithMithosAgreed) >= globals[story::GlobalId::Story]",
            "Story] < 12802999",
            "Story] == 12802999",
            "Story] = 12802999",
            "memory::i32[0x0810] <= bound_before(story::StoryStage::RaineSearchWithMithosAgreed)",
            "encoded(bound_before(story::StoryStage::RaineSearchWithMithosAgreed), 12802000 + 999)",
            "memory::i32[0x0814] <= 12802999",
            "ColetteAngelProgress] <= 12802999",
            "ColetteAngelProgress] <= story::ColetteAngelStage::VoicelessEligibilityLowerBound",
        ]);
    assert!(
        result
            .ids()
            .any(|id| id.native == "memory::snapshot32" && id.value == 12802999 && id.symbolic)
    );
}

#[test]
fn bound_before_does_not_infer_unregistered_character_ids_from_the_next_id() {
    let bytes = compile_body("result = (globals[story::GlobalId::FlanoirCompanion] <= 2);");
    let mut modules = ModuleEdits::default();
    *modules.edit("std::characters") =
        "script library; pub enum CharacterId { ModCompanion = 3 }".into();
    let result = render_with(Unspecified, &bytes, &modules.definitions())
        .shows(&["FlanoirCompanion] <= 2"])
        .omits(&["bound_before"]);
    result.identity("characters::CharacterId", 2, false);
}
