use crate::*;

#[test]
fn formation_slot_encodings_and_conditional_native_results_keep_their_domains() {
    check_body(
        "if ((native::find_party_member((-65536 | 1)) == 2)) { result = 1; }
        if ((native::get_title(2, 0) == 257)) { result = 1; }
        if ((native::field_system(13, 0) == 9)) { result = 1; }
        if ((native::field_system(14, 1) == 7)) { result = 1; }
        result = native::field_system(17, 5);
        result = native::field_system(17, 0);
        result = native::field_system(14, 10);",
        Context::Unspecified,
        &[
            "encoded(scenario::FormationSlotSelector::Slot1, -65536 | 1)",
            "characters::CharacterId::Colette",
            "characters::TitleId::ColetteFledglingChosen",
            "characters::CharacterId::Kratos",
            "argument: characters::CharacterId::Lloyd",
            "characters::CharacterId::Presea",
            "argument: characters::CharacterId::Sheena",
            "argument: 10",
        ],
        &["CharacterId::Reserved0", "CharacterId::Noishe"],
    );
}

#[test]
fn ring_modes_colors_and_query_results_use_distinct_operand_domains() {
    check_body(
        "result = native::configure_sorcerers_ring(13, 2);
        result = native::configure_sorcerers_ring(18, 2);
        result = native::configure_sorcerers_ring(19, 1);
        if ((native::configure_sorcerers_ring(-1, 0) == 14)) { result = 1; }",
        Context::Unspecified,
        &[
            "SorcerersRingMode::Lightning",
            "RingLightningColor::Red",
            "RingCallColor::Blue",
            "RingBubblePhase::Float",
            "SorcerersRingMode::Query",
            "SorcerersRingMode::Ice",
        ],
        &[],
    );
}

#[test]
fn global_stage_audits_distinguish_literals_from_deltas_counters_and_narrow_memory() {
    let result = check_body(
        "result = (memory::i32[0x0040] = s32(903000));
        if ((memory::i32[0x0040] < 1234567)) { result = 0; }
        result = (memory::i32[0x004c] = 1000);
        result = (memory::i32[0x0040] += 1000);
        result = (memory::i32[0x0040] + 1000);
        result = (memory::i16[0x0040] = 1000);
        result = (memory::i32[0x00fc] = 1000);
        result = (memory::i32[0x00e8] = 1000);
        result = (memory::i32[0x043c] = 1000);",
        Context::Unspecified,
        &[],
        &[],
    );
    let globals: Vec<_> = result
        .identities
        .iter()
        .filter(|id| id.native == "memory::constant32")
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
    let result = assert_rendering(&bytes, Context::Unspecified, &[], &[]);
    assert!(
        !result
            .identities
            .iter()
            .any(|id| id.native == "memory::constant32")
    );
}

#[test]
fn book_linkite_and_luin_stages_keep_equal_values_in_their_own_quest_words() {
    let result = check_body("result = (globals[story::GlobalId::BookOfRegeneration] = 40000);
        result = (globals[story::GlobalId::LinkiteTree] = 40000);
        result = (globals[story::GlobalId::LuinRebuilding] = 40000);
        if ((globals[story::GlobalId::BookOfRegeneration] < 50001)) { result = 0; }
        if (((9000 + 1000) == globals[story::GlobalId::BookOfRegeneration])) { result = 0; }
        result = (globals[story::GlobalId::LinkiteTree] = s32(30000));
        result = (globals[story::GlobalId::LinkiteTree] = 1500);
        result = (globals[story::GlobalId::LinkiteTree] = (globals[story::GlobalId::LinkiteTree] + 30000));
        result = (globals[story::GlobalId::BookOfRegeneration] += 1000);
        result = (globals[story::GlobalId::LuinDonationProgress] = 40000);",
        Context::Unspecified,
        &[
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
        ],
        &[],
    );
    for (address, domain) in [
        ("0xe4", "story::BookOfRegenerationStage"),
        ("0x130", "story::LinkiteTreeStage"),
        ("0xf8", "story::LuinRebuildingStage"),
    ] {
        assert!(identities_in(&result, domain).any(|id| id.value == 40000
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
        let result = assert_rendering_with(&bytes, &renamed, Context::Unspecified, &[], &[]);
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
    let story = sources.edit("std::story");
    story.replace_range(enum_declaration(story, "ColetteAngelStage"), "");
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
    let source = modules.edit("std::scenario");
    for domain in ["AmbientSoundControl", "SpatialSoundVolume"] {
        source.replace_range(enum_declaration(source, domain), "");
    }
    let partial = modules.definitions();
    let result = assert_rendering_with(&bytes, &partial, Context::Battle, &[], &[]);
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
    for context in [
        Context::Field,
        Context::FieldScene(373),
        Context::Battle,
        Context::World,
        Context::Skit,
        Context::Unspecified,
    ] {
        let result = assert_rendering(
            &bytes,
            context,
            &[
                "character_id: 999999",
                "actor_id: scenario::ActorSelector::Controlled",
                "characters::CharacterId::Colette",
                "title_id: characters::TitleId::ColetteFledglingChosen",
                "== characters::TitleId::ColetteFledglingChosen",
            ],
            &["character_id: scenario::ActorSelector::Controlled"],
        );
        let index = result
            .identities
            .iter()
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
    let selected = modules.definitions();
    assert_rendering_with(
        &bytes,
        &selected,
        Context::Unspecified,
        &["character_id: characters::CharacterId::ExplicitRecordIndex"],
        &[],
    );
}

#[test]
fn quest_words_use_their_own_selected_stage_enum() {
    for (word, domain, value, name) in [
        ("LuinRebuilding", "LuinRebuildingStage", 1000, "Ruined"),
        (
            "BookOfRegeneration",
            "BookOfRegenerationStage",
            40000,
            "ThodaStatueRetrievalPhase",
        ),
        (
            "LinkiteTree",
            "LinkiteTreeStage",
            40000,
            "LinkiteOcarinaReceived",
        ),
        (
            "PalmacostaRanchAssaultRoute",
            "PalmacostaRanchAssaultStage",
            6000,
            "MagniusConfrontationStarted",
        ),
        (
            "PalmacostaRanchDorrRoute",
            "PalmacostaRanchDorrStage",
            6000,
            "NeilCardKeyInfiltrationAgreed",
        ),
        (
            "AsgardRanch",
            "AsgardRanchStage",
            6000,
            "AsgardRestDepartureAgreed",
        ),
        (
            "FireSealProgress",
            "FireSealStage",
            21000,
            "GuardianBattleAftermath",
        ),
        (
            "WaterSealProgress",
            "WaterSealStage",
            21000,
            "SealReleaseConversationComplete",
        ),
        (
            "WindSealProgress",
            "WindSealStage",
            21000,
            "SealReleaseConversationComplete",
        ),
        (
            "LightSealProgress",
            "LightSealStage",
            21000,
            "SealReleaseConversationComplete",
        ),
        (
            "BoltzmansBookRouteA",
            "BoltzmanTowerKeyStage",
            20000,
            "PiccaringPilgrimageLearned",
        ),
        (
            "BoltzmansBookRouteB",
            "PietroInfiltrationStage",
            11000,
            "SophiaReportedPietroDead",
        ),
        (
            "AsgardRanchFirstPartRouteA",
            "AsgardRanchEarlyRouteStage",
            50000,
            "LuinEscapeAftermathComplete",
        ),
        (
            "AsgardRanchFirstPartRouteB",
            "AsgardRanchLaterRouteStage",
            50000,
            "HimaPietroVisitAgreed",
        ),
        (
            "ManaLeafHerbRoute",
            "ManaLeafHerbStage",
            1500,
            "YmirWhiteSeedPlanted",
        ),
        (
            "ShadowPactRoute",
            "ShadowPactStage",
            32400,
            "SecondLinkedBlockMoveStarted",
        ),
        (
            "CelsiusPactRoute",
            "CelsiusPactStage",
            41000,
            "CelsiusBattleRetryAvailable",
        ),
        (
            "GnomePactRoute",
            "GnomePactStage",
            41000,
            "GnomeBattleRetryAvailable",
        ),
        (
            "KateRescueRoute",
            "KateRescueStage",
            3000,
            "ColiseumRescueRegistrationAccepted",
        ),
        (
            "SideEvent",
            "SideEventState",
            80101,
            "ColiseumSingleBeginner",
        ),
    ] {
        let bytes = compile_body(&format!(
            "result = (globals[story::GlobalId::{word}] == {value});"
        ));
        assert_rendering(
            &bytes,
            Context::Unspecified,
            &[&format!("== story::{domain}::{name}")],
            &[],
        );

        let mut modules = ModuleEdits::default();
        let story = modules.edit("std::story");
        // Other stage enums can contain the same discriminant and member spelling.
        let range = enum_declaration(story, domain);
        let renamed = story[range.clone()].replace(
            &format!("{name} = {value}"),
            &format!("EditedStage = {value}"),
        );
        story.replace_range(range, &renamed);
        let selected = modules.definitions();
        assert_rendering_with(
            &bytes,
            &selected,
            Context::Unspecified,
            &[&format!("== story::{domain}::EditedStage")],
            &[],
        );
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
    for (body, expected, scalar) in [
        (
            "result = native::start_battle_simple(u16(4),13,0); result = 4;",
            "formation_id: u16(battle::FormationId::Vidarr)",
            "result = 4;",
        ),
        (
            "result = native::create_particle(u16(25),s32(32767),73,491,-1,10,20,30,50,255,-8,33,8); result = 25;",
            "sprite: u16(scenario::ParticleRecipe::FallingLeaf)",
            "result = 25;",
        ),
        (
            "native::configure_actor_bone_translation(999996,u16(2),84,s32(73),u16(491),s16(-1),0);",
            "controller_slot: u16(scenario::BoneControllerSlot::Slot2)",
            "s32(73)",
        ),
        (
            "result = native::create_effect_object(32,60,0,0,0,3,4,0,199,25,200,-1,34,0);",
            "sprite: scenario::ParticleRecipe::TextureSlot0",
            "speed_percent: 199",
        ),
        (
            "native::wait_actor_animation_frame(4,(2 + 1));",
            "actor_id: characters::CharacterId::Raine",
            "frame: 2 + 1",
        ),
        (
            "native::snapshot_party((0 + 1)); native::snapshot_party(memory::i16[0x814]);",
            "encoded(scenario::PartySnapshotOperation::Clear, 0 + 1)",
            "operation: memory::i16[0x0814]",
        ),
        (
            "result = native::configure_screen_copy(s16(2),native::random_mod(2));",
            "command: s16(scenario::ScreenCopyCommand::ReadPass0Depth)",
            "depth_hundredths: native::random_mod(",
        ),
        (
            "result = native::remove_party_member(1); result = native::configure_monster_knowledge(36,1);",
            "characters::CharacterId::Lloyd",
            "monsters::MonsterId::Zombie",
        ),
        (
            "result = (memory::i32[0x015C] = native::set_character_costume(1,-1));
             result = native::set_character_costume(1,memory::i32[0x015C]);",
            "SavedCostume0] = native::set_character_costume(",
            "costume_or_minus_one: globals[story::GlobalId::SavedCostume0]",
        ),
        (
            "native::adjust_party_vitals((3 + 1)); native::add_gald(s16(-1));",
            "encoded(scenario::PartyVitalsMode::RestoreHp10Percent, 3 + 1)",
            "s16(-1)",
        ),
        (
            "result = native::read_result_register(u16(1)); result = 1;",
            "register: u16(scenario::ResultRegister::Slot1)",
            "result = 1;",
        ),
        (
            "native::create_scene_actor(4,u16(363),s32(13),s16(-1),90,u16(363),0,1);",
            "resource: u16(resources::FieldModelId::SorcerersRingStation)",
            "actor_id: 4",
        ),
        (
            "native::spawn_collision_actor(-100,0,0,0,13,u16(363),0,0);",
            "resource: u16(resources::FieldModelId::SorcerersRingStation)",
            "actor_id: -100",
        ),
        (
            "result = native::configure_figurine(u16(0),s16(50)); result = 50;",
            "figurine_id: s16(figurines::FigurineId::FrankBrunel)",
            "result = 50;",
        ),
        (
            "native::configure_rendering(128,u16(1)); native::configure_rendering(memory::i32[0x0810],1);",
            "value: u16(scenario::RenderingToggle::Enabled)",
            "command: memory::i32[0x0810], value: 1",
        ),
        (
            "native::configure_actor_animation(1,-1,12,1,0); native::set_actor_animation_flags(1,s16(0));",
            "flags: scenario::AnimationFlag::None",
            "flags: s16(scenario::AnimationControl::Resume)",
        ),
        (
            "native::preload_voice_bank(655446,u16(0)); result = 655446;",
            "voice_archive(resources::VoiceArchiveReference::EventScenes001Through009, 86)",
            "result = 655446;",
        ),
    ] {
        check_body(body, Context::Field, &[expected, scalar], &[]);
    }
    for invalid in [
        "voice_archive(1,0)",
        "voice_archive(-1,0)",
        "voice_archive(0x100000000,0)",
        "voice_archive(0xA0000,-1)",
        "voice_archive(0xA0000,65536)",
    ] {
        let input = source(&format!("result = {invalid};"));
        assert!(
            scenario::compile("invalid-voice", &input, definitions()).is_err(),
            "{invalid}"
        );
    }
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
    for (context, count) in [(Context::Field, 2), (Context::Battle, 1)] {
        let result = assert_rendering(
            &bytes,
            context,
            &[
                "sound_id: 32805",
                "result = 32805;",
                "red: 80",
                "green: 248",
                "blue: 299",
                "amplitude: 181",
                "decay_ticks: 394",
                "duration_ticks: 181",
                "brake_on_stop: 394",
            ],
            &[],
        );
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
    let mut modules = ModuleEdits::default();
    let effects = modules.edit("std::effects");
    *effects = effects.replace("MachineryDrive = 405,", "EditedDrive = 405,");
    let selected = modules.definitions();
    assert_rendering_with(
        &bytes,
        &selected,
        Context::Field,
        &["u16(effects::EffectId::EditedDrive)"],
        &["effects::EffectId::MachineryDrive"],
    );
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
    let result = assert_rendering(
        &bytes,
        Context::Unspecified,
        &["model: 14", "parameter0: 14", "x: 14"],
        &[],
    );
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
        identities_in(&result, "scenario::EmitterRecipe")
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
        let mut modules = ModuleEdits::default();
        let module = modules.edit("std::scenario");
        *module = module.replace("Portal = 14,", replacement);
        let selected = modules.definitions();
        assert_rendering_with(
            &bytes,
            &selected,
            Context::Unspecified,
            &[expected],
            &[absent],
        );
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
    for context in [
        Context::Field,
        Context::FieldScene(511),
        Context::Unspecified,
    ] {
        let result = assert_rendering(
            &bytes,
            context,
            &[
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
            ],
            &[],
        );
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
    for context in [Context::Field, Context::Battle, Context::Unspecified] {
        let result = assert_rendering(
            &bytes,
            context,
            &[
                "rule: 6, value: -1",
                "rule: -1, value: 0",
                "rule: memory::i32[0x0810], value: 3",
                "encoded(scenario::BattleRule::AttackPercent, 1 + 2)",
                "value: s16(-25)",
                "result = 3;",
            ],
            &[],
        );
        for rule in BattleRule::ALL {
            assert!(result.source.contains(&format!(
                "rule: scenario::BattleRule::{}, value: u16({})",
                rule.name(),
                rule.raw()
            )));
        }
        assert_eq!(result.identities.len(), 9);
        assert_eq!(
            result.identities.iter().filter(|id| !id.symbolic).count(),
            2
        );
        assert!(
            result
                .identities
                .iter()
                .all(|id| id.native == "configure_battle_rules"
                    && id.parameter == "rule"
                    && id.domain == "scenario::BattleRule")
        );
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
    let result = check_body(
        &body,
        Context::Unspecified,
        &[
            "slot: -1",
            "slot: 6",
            "slot: memory::i16[0x0810]",
            "encoded(items::EquipmentSlot::Arm, 2 + 3)",
            "item_id: items::ItemId::OrangeGel",
            "== items::ItemId::OrangeGel",
            "result = 5;",
        ],
        &[],
    );
    for slot in EquipmentSlot::ALL {
        for width in ["u16", "s16"] {
            assert!(result.source.contains(&format!(
                "slot: {width}(items::EquipmentSlot::{})",
                slot.name()
            )));
        }
    }
    let slots: Vec<_> = identities_in(&result, "items::EquipmentSlot").collect();
    assert_eq!(slots.len(), 15);
    assert_eq!(slots.iter().filter(|id| !id.symbolic).count(), 2);
    assert!(slots.iter().all(|id| id.parameter == "slot"
        && matches!(id.native.as_str(), "get_equipped_item" | "unequip_item")));
}
