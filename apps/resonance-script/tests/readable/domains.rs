use crate::*;

// Fixed cases use tab-separated columns to keep script inputs and the two
// independent observations together. The complete script appears on failure.
fn cases(table: &str) -> impl Iterator<Item = (&str, &str, &str)> {
    assert!(!table.is_empty());
    table.lines().map(|line| {
        let (first, rest) = line.split_once('\t').expect("missing second column");
        let (second, third) = rest.split_once('\t').expect("missing third column");
        (first, second, third)
    })
}

#[test]
fn formation_slot_encodings_and_conditional_native_results_keep_their_domains() {
    render_body(
        Unspecified,
        "if ((native::find_party_member((-65536 | 1)) == 2)) { result = 1; }
        if ((native::get_title(2, 0) == 257)) { result = 1; }
        if ((native::field_system(13, 0) == 9)) { result = 1; }
        if ((native::field_system(14, 1) == 7)) { result = 1; }
        result = native::field_system(17, 5);
        result = native::field_system(17, 0);
        result = native::field_system(14, 10);",
    )
    .shows(&[
        "encoded(scenario::FormationSlotSelector::Slot1, -65536 | 1)",
        "characters::CharacterId::Colette",
        "characters::TitleId::ColetteFledglingChosen",
        "characters::CharacterId::Kratos",
        "argument: characters::CharacterId::Lloyd",
        "characters::CharacterId::Presea",
        "argument: characters::CharacterId::Sheena",
        "argument: 10",
    ])
    .omits(&["CharacterId::Reserved0", "CharacterId::Noishe"]);
}

#[test]
fn ring_modes_colors_and_query_results_use_distinct_operand_domains() {
    render_body(
        Unspecified,
        "result = native::configure_sorcerers_ring(13, 2);
        result = native::configure_sorcerers_ring(18, 2);
        result = native::configure_sorcerers_ring(19, 1);
        if ((native::configure_sorcerers_ring(-1, 0) == 14)) { result = 1; }",
    )
    .shows(&[
        "SorcerersRingMode::Lightning",
        "RingLightningColor::Red",
        "RingCallColor::Blue",
        "RingBubblePhase::Float",
        "SorcerersRingMode::Query",
        "SorcerersRingMode::Ice",
    ]);
}

#[test]
fn global_stage_audits_distinguish_literals_from_deltas_counters_and_narrow_memory() {
    let result = render_body(
        Unspecified,
        "result = (memory::i32[0x0040] = s32(903000));
        if ((memory::i32[0x0040] < 1234567)) { result = 0; }
        result = (memory::i32[0x004c] = 1000);
        result = (memory::i32[0x0040] += 1000);
        result = (memory::i32[0x0040] + 1000);
        result = (memory::i16[0x0040] = 1000);
        result = (memory::i32[0x00fc] = 1000);
        result = (memory::i32[0x00e8] = 1000);
        result = (memory::i32[0x043c] = 1000);",
    );
    let globals: Vec<_> = result
        .origin("memory::constant32")
        .map(|id| {
            (
                id.domain.as_str(),
                id.parameter.as_str(),
                id.value,
                id.symbolic,
            )
        })
        .collect();
    assert_eq!(
        globals,
        [
            ("story::StoryStage", "0x40/0x10", 903000, true),
            ("story::StoryStage", "0x40/0x25", 1234567, false),
            ("story::ColetteAngelStage", "0x4c/0x10", 1000, true),
            ("story::CelsiusPactStage", "0xe8/0x10", 1000, true),
        ]
    );

    let bytes = binary::assemble(
        ".code_base 4\n.word 4\n.word 0\n.word 0\n.word 0\nload.s32 64\nliteral:\npush.s32 903000\ncalc 0x10\ncalc 0\nend\njump literal\n",
    ).unwrap();
    let result = render(Unspecified, &bytes);
    assert_eq!(
        result.origin("memory::constant32").count(),
        0,
        "{}",
        result.source
    );
}

#[test]
fn book_linkite_and_luin_stages_keep_equal_values_in_their_own_quest_words() {
    let result = render_body(Unspecified, "result = (globals[story::GlobalId::BookOfRegeneration] = 40000);
        result = (globals[story::GlobalId::LinkiteTree] = 40000);
        result = (globals[story::GlobalId::LuinRebuilding] = 40000);
        if ((globals[story::GlobalId::BookOfRegeneration] < 50001)) { result = 0; }
        if (((9000 + 1000) == globals[story::GlobalId::BookOfRegeneration])) { result = 0; }
        result = (globals[story::GlobalId::LinkiteTree] = s32(30000));
        result = (globals[story::GlobalId::LinkiteTree] = 1500);
        result = (globals[story::GlobalId::LinkiteTree] = (globals[story::GlobalId::LinkiteTree] + 30000));
        result = (globals[story::GlobalId::BookOfRegeneration] += 1000);
        result = (globals[story::GlobalId::LuinDonationProgress] = 40000);").shows(&[
            "BookOfRegeneration] = story::BookOfRegenerationStage::ThodaStatueRetrievalPhase",
            "LinkiteTree] = story::LinkiteTreeStage::LinkiteOcarinaReceived",
            "LuinRebuilding] = story::LuinRebuildingStage::WorldModelRestoredBoundary",
            "story::BookOfRegenerationStage::ConsultationSynopsisUpperBound",
            "encoded(story::BookOfRegenerationStage::HakonesiaImposterPursuitAgreed, 9000 + 1000)",
            "LinkiteTree] = s32(story::LinkiteTreeStage::FluteConstructionPlanAgreed)",
            "LinkiteTree] = 1500",
            "LinkiteTree] = globals[story::GlobalId::LinkiteTree] + 30000",
            "BookOfRegeneration] += 1000",
            "LuinDonationProgress] = 40000",
        ]);
    for (address, domain) in [
        ("0xe4", "story::BookOfRegenerationStage"),
        ("0x130", "story::LinkiteTreeStage"),
        ("0xf8", "story::LuinRebuildingStage"),
    ] {
        assert!(result.domain(domain).any(|id| id.value == 40000
            && id.parameter == format!("{address}/0x10")
            && id.symbolic));
    }
}

#[test]
fn book_and_linkite_require_their_supplied_stage_catalogues_without_equal_value_fallbacks() {
    for (global, domain, name) in [
        (
            "BookOfRegeneration",
            "BookOfRegenerationStage",
            "ThodaStatueRetrievalPhase",
        ),
        ("LinkiteTree", "LinkiteTreeStage", "LinkiteOcarinaReceived"),
    ] {
        let bytes = compile_body(&format!(
            "result = (globals[story::GlobalId::{global}] = 40000);"
        ));
        let mut sources = ModuleEdits::default();
        let renamed = sources.replace_members(
            "std::story",
            &[(&format!("{name} = 40000"), &format!("{name}ForMod = 40000"))],
        );
        let result = render_with(Unspecified, &bytes, &renamed);
        assert!(result.source.contains(&format!("{domain}::{name}ForMod")));

        let story = sources.edit("std::story");
        story.replace_range(enum_declaration(story, domain), "");
        assert!(story.contains("pub enum LuinRebuildingStage"));
        let partial = sources.definitions();
        assert_diagnostic(
            scenario::decompile(&bytes, &partial),
            &format!("missing std::story::{domain} definitions"),
        );
    }
}

#[test]
fn missing_identity_definitions_are_an_error_instead_of_a_numeric_decompile() {
    let text = source("native::set_event_bit(104);");
    let bytes = scenario::compile("numeric", &text, &Definitions::default()).unwrap();
    assert_diagnostic(
        scenario::decompile(&bytes, &Definitions::default()),
        "missing std::story::StoryFlag definitions",
    );
}

#[test]
fn a_known_global_requires_its_scoped_value_definitions() {
    let bytes = compile_body("result = (memory::i32[0x004c] = 1000);");
    let mut sources = ModuleEdits::default();
    sources.remove_enums("std::story", &["ColetteAngelStage"]);
    let partial = sources.definitions();
    assert_diagnostic(
        scenario::decompile(&bytes, &partial),
        "missing std::story::ColetteAngelStage definitions",
    );
}

#[test]
fn actor_audio_in_battle_keeps_ignored_arguments_numeric_without_requiring_domains() {
    let bytes = compile_body(
        "native::set_actor_ambient_sound(999999, 289, 255, 2000);
        native::set_actor_ambient_sound(4, -1, 255, 289);
        native::play_actor_sound(999999, 289, 255, 2000);",
    );
    let mut modules = ModuleEdits::default();
    modules.remove("std::effects");
    modules.remove_enums(
        "std::scenario",
        &["AmbientSoundControl", "SpatialSoundVolume"],
    );
    let result = render_with(Battle, &bytes, &modules.definitions());
    assert!(result.identities.is_empty());
    assert!(result.source.contains("sound_id: -1"));
    assert!(result.source.contains("volume: 255"));
}

#[test]
fn equipped_title_character_index_does_not_acquire_the_controlled_actor_alias() {
    let bytes = compile_body(
        "result = native::set_equipped_title(999999, -1);
        result = native::set_equipped_title(2, 257);
        if (native::set_equipped_title(2, -1) == 257) { result = 1; }
        result = native::get_actor_property(999999, 10);",
    );
    for context in [Field, FieldScene(373), Battle, World, Skit, Unspecified] {
        let result = render(context, &bytes)
            .shows(&[
                "character_id: 999999",
                "actor_id: scenario::ActorSelector::Controlled",
                "characters::CharacterId::Colette",
                "title_id: characters::TitleId::ColetteFledglingChosen",
                "== characters::TitleId::ColetteFledglingChosen",
            ])
            .omits(&["character_id: scenario::ActorSelector::Controlled"]);
        let index = result
            .ids()
            .find(|identity| {
                identity.native == "set_equipped_title"
                    && identity.parameter == "character_id"
                    && identity.value == 999999
            })
            .unwrap();
        assert_eq!(index.domain, "characters::CharacterId");
        assert!(!index.symbolic);
    }
    // An explicitly supplied character definition can still name the raw
    // record index; the decompiler must not substitute an actor selector.
    let mut modules = ModuleEdits::default();
    let module = modules.edit("std::characters");
    assert_eq!(module.matches("pub enum CharacterId {").count(), 1);
    *module = module.replace(
        "pub enum CharacterId {",
        "pub enum CharacterId { ExplicitRecordIndex = 999999,",
    );
    render_with(Unspecified, &bytes, &modules.definitions())
        .shows(&["character_id: characters::CharacterId::ExplicitRecordIndex"]);
}

#[test]
fn quest_words_use_their_own_selected_stage_enum() {
    for (word, value, expected) in cases(include_str!("quest_stages.tsv")) {
        let (domain, name) = expected.split_once("::").unwrap();
        let bytes = compile_body(&format!(
            "result = (globals[story::GlobalId::{word}] == {value});"
        ));
        render(Unspecified, &bytes).shows(&[&format!("== story::{expected}")]);

        let mut modules = ModuleEdits::default();
        let story = modules.edit("std::story");
        // Other stage enums can contain the same discriminant and member spelling.
        let range = enum_declaration(story, domain);
        let renamed = story[range.clone()].replace(
            &format!("{name} = {value}"),
            &format!("EditedStage = {value}"),
        );
        story.replace_range(range, &renamed);
        render_with(Unspecified, &bytes, &modules.definitions())
            .shows(&[&format!("== story::{domain}::EditedStage")]);
        let story = modules.edit("std::story");
        story.replace_range(
            enum_declaration(story, domain),
            &format!("pub enum OtherStages {{ EditedStage = {value} }}"),
        );
        let wrong = modules.definitions();
        assert_diagnostic(
            scenario::decompile(&bytes, &wrong),
            &format!("missing std::story::{domain}"),
        );
    }
}

#[test]
fn selected_native_members_apply_only_to_their_consuming_operand() {
    for (body, expected, scalar) in cases(include_str!("native_operands.tsv")) {
        render_body(Field, body).shows(&[expected, scalar]);
    }
    render_body(
        Field,
        "result = (memory::i32[0x015C] = native::set_character_costume(1,-1));
             result = native::set_character_costume(1,memory::i32[0x015C]);",
    )
    .shows(&[
        "SavedCostume0] = native::set_character_costume(",
        "costume_or_minus_one: globals[story::GlobalId::SavedCostume0]",
    ]);
    reject_expressions(&[
        "voice_archive(1,0)",
        "voice_archive(-1,0)",
        "voice_archive(0x100000000,0)",
        "voice_archive(0xA0000,-1)",
        "voice_archive(0xA0000,65536)",
    ]);
    assert_eq!(
        compile_body("result = voice_archive(0xffff0000,65535);"),
        compile_body("result = -1;")
    );
}

#[test]
fn effect_cues_name_only_consumed_sound_operands() {
    let mut body = String::new();
    let cues = [
        (6, "TreasureReward"),
        (28, "TreasureChest"),
        (29, "TreasureBag"),
        (33, "MenuOpen"),
        (36, "AcquisitionFanfare"),
        (37, "LearningFanfare"),
        (71, "BodyImpact"),
        (80, "SuccessFanfare"),
        (94, "SilentPlaceholder0094"),
        (130, "BattleEntry"),
        (156, "DoorKnock"),
        (181, "LowRumble"),
        (187, "ElectricalDischarge"),
        (189, "ElectronicBeep"),
        (195, "WeaponReady"),
        (210, "StoneFloorCollapse"),
        (239, "MechanicalSlide"),
        (246, "MechanismSignal"),
        (248, "MachineryMotionVariant0248"),
        (263, "RingRadar"),
        (275, "MagicalFade"),
        (282, "JumpTakeoff"),
        (283, "LandingImpact"),
        (299, "AlarmSignal"),
        (306, "ElevatorDepartureBeep"),
        (320, "RingModeChange"),
        (366, "TeleportPadActivation"),
        (367, "TeleportDissolve"),
        (373, "WonderChefPoof"),
        (384, "FireAmbience"),
        (385, "SurfAmbience"),
        (386, "FlowingWaterAmbience"),
        (394, "WaterfallAmbience"),
        (405, "MachineryDrive"),
        (459, "YmirBoarImpact"),
        (460, "YmirBirdCall"),
    ];
    for (id, _) in cues {
        body.push_str(&format!(
            "native::play_sound_simple(u16({id}),0);
            native::set_actor_ambient_sound(101,s32({id}),100,1200);
            native::move_actor(101,{id},0,0,60); result = {id};"
        ));
    }
    body.push_str(
        "native::play_sound_simple(32805,0); result = 32805;
        native::configure_camera_fog(1,0,0,80,248,299);
        native::shake_camera(181,394,0); native::rumble_controller(0,181,394);",
    );
    let bytes = compile_body(&body);
    for (context, count) in [(Field, 2), (Battle, 1)] {
        let result = render(context, &bytes).shows(&[
            "sound_id: 32805",
            "result = 32805;",
            "red: 80",
            "green: 248",
            "blue: 299",
            "amplitude: 181",
            "decay_ticks: 394",
            "duration_ticks: 181",
            "brake_on_stop: 394",
        ]);
        for (id, name) in cues {
            let symbol = format!("effects::EffectId::{name}");
            let expected_width = format!("u16({symbol})");
            // Include the following delimiter when counting names with common prefixes.
            assert_eq!(
                result.source.matches(&format!("{symbol})")).count(),
                count,
                "{id} {context:?}"
            );
            assert!(result.source.contains(&expected_width));
            assert!(result.source.contains(&format!("x: {id},")));
            assert!(result.source.contains(&format!("result = {id};")));
        }
    }
    let selected = ModuleEdits::default().replace_members(
        "std::effects",
        &[("MachineryDrive = 405,", "EditedDrive = 405,")],
    );
    render_with(Field, &bytes, &selected)
        .shows(&["u16(effects::EffectId::EditedDrive)"])
        .omits(&["effects::EffectId::MachineryDrive"]);
}

#[test]
fn emitter_recipes_name_only_the_constructor_selector_and_follow_supplied_definitions() {
    use symphonia_constants::EmitterRecipe;

    let mut body = String::new();
    let unknown = [-1, 2, 3, 5, 6, 7, 8, 35, 69, 76, 999];
    for recipe in EmitterRecipe::ALL {
        body.push_str(&format!(
            "native::create_effect_emitter(3001,14,0,0,14,u16({}),0,0,14,0,0,0,0,0,0,0,0,0);",
            recipe.raw()
        ));
    }
    for id in unknown {
        body.push_str(&format!(
            "native::create_effect_emitter(3001,0,0,0,0,s32({id}),0,0,0,0,0,0,0,0,0,0,0,0);"
        ));
    }
    let bytes = compile_body(&body);
    let result = render(Unspecified, &bytes).shows(&["model: 14", "parameter0: 14", "x: 14"]);
    for recipe in EmitterRecipe::ALL {
        assert!(result.source.contains(&format!(
            "recipe: u16(scenario::EmitterRecipe::{})",
            recipe.name()
        )));
    }
    for id in unknown {
        assert!(result.source.contains(&format!("recipe: s32({id})")));
    }
    assert_eq!(
        result
            .domain("scenario::EmitterRecipe")
            .filter(|id| id.symbolic)
            .count(),
        EmitterRecipe::ALL.len()
    );

    for (replacement, expected, absent) in [
        (
            "ModPortal = 14,",
            "recipe: u16(scenario::EmitterRecipe::ModPortal)",
            "EmitterRecipe::Portal",
        ),
        ("", "recipe: u16(14)", "EmitterRecipe::Portal"),
    ] {
        ModuleEdits::default()
            .scenario(&bytes, &[("Portal = 14,", replacement)])
            .shows(&[expected])
            .omits(&[absent]);
    }
}

#[test]
fn trigger_geometry_arguments_keep_record_keys_and_coordinates_numeric() {
    let bytes = compile_body(
        "native::create_automatic_line_trigger(491, u16(491), s32(73), s16(-1), (360 + 3), 13, 90, u16(850));
        native::create_touch_line_trigger(999999, 491, 73, 13, 363, 90, 0, -1);
        native::create_confirmed_line_trigger(73, u16(491), s32(850), -1, 1, 2, 3, 4, 5, 6, 200);
        native::create_triangle_trigger(1, 10, 20, 30, 40, 50, 60, 70, 80, 90, 100);
        native::remove_automatic_event_triggers(491);
        native::remove_touch_triggers(999999);
        native::remove_confirmed_triggers(73);",
    );
    for context in [Field, FieldScene(511), Unspecified] {
        let result = render(context, &bytes).shows(&[
            "record_key: 491",
            "record_key: 999999",
            "record_key: 73",
            "record_key: 1",
            "x0: u16(491)",
            "y0: s32(73)",
            "z0: s16(-1)",
            "x1: 360 + 3",
            "height: u16(850)",
            "value_10: u16(491)",
            "value_12: s32(850)",
            "value_14: -1",
            "x2: 70",
            "y2: 80",
            "z2: 90",
            "height: 100",
            "native::remove_automatic_event_triggers(record_key: 491)",
            "native::remove_touch_triggers(record_key: 999999)",
            "native::remove_confirmed_triggers(record_key: 73)",
        ]);
        assert!(result.identities.is_empty(), "{:?}", result.identities);
    }
}

#[test]
fn battle_rule_selectors_name_the_service_without_retyping_values() {
    use symphonia_constants::BattleRule;

    let mut body = String::new();
    for rule in BattleRule::ALL {
        let id = rule.raw();
        body.push_str(&format!(
            "result = native::configure_battle_rules({id},u16({id}));"
        ));
    }
    body.push_str(
        "result = native::configure_battle_rules(6,-1); result = native::configure_battle_rules(-1,0);
        result = native::configure_battle_rules(memory::i32[0x810],3);
        result = native::configure_battle_rules((1 + 2),s16(-25)); result = 3;",
    );
    let bytes = compile_body(&body);
    for context in [Field, Battle, Unspecified] {
        let result = render(context, &bytes).shows(&[
            "rule: 6, value: -1",
            "rule: -1, value: 0",
            "rule: memory::i32[0x0810], value: 3",
            "encoded(scenario::BattleRule::AttackPercent, 1 + 2)",
            "value: s16(-25)",
            "result = 3;",
        ]);
        for rule in BattleRule::ALL {
            assert!(result.source.contains(&format!(
                "rule: scenario::BattleRule::{}, value: u16({})",
                rule.name(),
                rule.raw()
            )));
        }
        assert_eq!(result.identities.len(), 9);
        result.numeric(2);
        assert!(result.ids().all(|id| id.native == "configure_battle_rules"
            && id.parameter == "rule"
            && id.domain == "scenario::BattleRule"));
    }
}

#[test]
fn equipment_slots_type_queries_and_removals_without_retyping_item_results() {
    use symphonia_constants::EquipmentSlot;

    let mut body = String::new();
    for slot in EquipmentSlot::ALL {
        let id = slot.raw();
        body.push_str(&format!("if (native::get_equipped_item(999999,u16({id})) == 3) {{ native::unequip_item(1,s16({id})); }}"));
    }
    body.push_str(
        "result = native::get_equipped_item(1,-1); native::unequip_item(1,6);
        result = native::get_equipped_item(1,memory::i16[0x810]); native::unequip_item(1,(2 + 3));
        native::equip_item(1,3); result = 5;",
    );
    let result = render_body(Unspecified, &body).shows(&[
        "slot: -1",
        "slot: 6",
        "slot: memory::i16[0x0810]",
        "encoded(items::EquipmentSlot::Arm, 2 + 3)",
        "item_id: items::ItemId::OrangeGel",
        "== items::ItemId::OrangeGel",
        "result = 5;",
    ]);
    for slot in EquipmentSlot::ALL {
        for width in ["u16", "s16"] {
            assert!(result.source.contains(&format!(
                "slot: {width}(items::EquipmentSlot::{})",
                slot.name()
            )));
        }
    }
    let slots: Vec<_> = result.domain("items::EquipmentSlot").collect();
    assert_eq!(slots.len(), 15);
    assert_eq!(slots.iter().filter(|id| !id.symbolic).count(), 2);
    assert!(slots.iter().all(|id| id.parameter == "slot"
        && matches!(id.native.as_str(), "get_equipped_item" | "unequip_item")));
}
