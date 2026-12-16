use super::*;
use crate::scenario::{compile, decode::decompile_with_profiles};

fn definitions(lightning: &str, actors: &str) -> Definitions {
    Definitions::from_sources(&BTreeMap::from([
        (
            "std::story".into(),
            format!(
                "script library; pub enum StoryFlag {{ Unrelated = 999 }}
                    {lightning} {actors}"
            ),
        ),
        (
            "std::items".into(),
            "script library; pub enum ItemId { Item150 = 150 }".into(),
        ),
    ]))
    .unwrap()
}

fn original_definitions() -> Definitions {
    definitions(
        "pub enum DebugLightningFlag { BlueSelected = 150 }",
        "pub enum DebugActorSlotFlag { Actor32InUse = 150 }",
    )
}

fn fixture(body: &str) -> Vec<u8> {
    let source = format!(
        "script scenario; code_base = 4;
            data {{ word(4); pc(entry); offset(auxiliary); word(0); }}
            task entry() {{ {body} end; }}
            auxiliary: data {{ hex(\"AABB\"); }}"
    );
    compile("profile", &source, &original_definitions()).unwrap()
}

fn entries(bytes: &[u8]) -> Vec<Entry> {
    let digest = Sha256::digest(bytes).into();
    symphonia_script::scenario::analyze(bytes)
        .unwrap()
        .instructions
        .values()
        .filter(|i| i.encoding.mnemonic == "proc")
        .map(|i| Entry {
            digest,
            host: Host::Field,
            pc: i.pc,
            native: "set_event_bit",
            parameter: "bit",
            value: 150,
            domain: "story::DebugLightningFlag",
        })
        .collect()
}

fn decompile(
    bytes: &[u8],
    definitions: &Definitions,
    context: Context,
    catalog: &[Entry],
) -> super::super::Decompilation {
    let result = decompile_with_profiles(
        bytes,
        definitions,
        context,
        OperandProfiles::from_catalog(bytes, context, catalog),
    )
    .unwrap();
    assert_eq!(
        compile("profile", &result.source, definitions).unwrap(),
        bytes
    );
    result
}

#[test]
fn identical_bits_get_operand_specific_names_from_the_supplied_definitions() {
    let bytes = fixture("native::set_event_bit(150); native::set_event_bit(150);");
    let mut catalog = entries(&bytes);
    catalog[1].domain = "story::DebugActorSlotFlag";
    for context in [
        Context::Unspecified,
        Context::Field,
        Context::FieldScene(123),
    ] {
        let result = decompile(&bytes, &original_definitions(), context, &catalog);
        assert!(
            result
                .source
                .contains("story::DebugLightningFlag::BlueSelected")
        );
        assert!(
            result
                .source
                .contains("story::DebugActorSlotFlag::Actor32InUse")
        );
    }
    let renamed = definitions(
        "pub enum DebugLightningFlag { ModdedBlueName = 150 }",
        "pub enum DebugActorSlotFlag { ModdedActorName = 150 }",
    );
    let result = decompile(&bytes, &renamed, Context::Field, &catalog);
    assert!(
        result
            .source
            .contains("story::DebugLightningFlag::ModdedBlueName")
    );
    assert!(
        result
            .source
            .contains("story::DebugActorSlotFlag::ModdedActorName")
    );
    assert!(!result.source.contains("BlueSelected"));
    assert!(!result.source.contains("Actor32InUse"));

    for (lightning, actors) in [
        ("", ""),
        (
            "pub enum DebugLightningFlag { DifferentValue = 151 }",
            "pub enum DebugActorSlotFlag { DifferentValue = 151 }",
        ),
        (
            "pub enum UnrelatedLightningFlag { BlueSelected = 150 }",
            "pub enum UnrelatedActorFlag { Actor32InUse = 150 }",
        ),
    ] {
        let result = decompile(
            &bytes,
            &definitions(lightning, actors),
            Context::Field,
            &catalog,
        );
        assert!(
            result
                .identities
                .iter()
                .all(|id| id.domain == "story::StoryFlag")
        );
        assert!(result.identities.iter().all(|id| !id.symbolic));
    }
}

#[test]
fn any_binary_change_or_nonfield_host_disables_the_profile() {
    let bytes = fixture("native::set_event_bit(150); native::set_event_bit(150);");
    let catalog = entries(&bytes);
    let definitions = original_definitions();
    for context in [Context::World, Context::Battle, Context::Skit] {
        let result = decompile(&bytes, &definitions, context, &catalog);
        assert!(
            result
                .identities
                .iter()
                .all(|id| id.domain == "story::StoryFlag")
        );
    }
    let mut changed_data = bytes.clone();
    *changed_data.last_mut().unwrap() ^= 1;
    let changed_code = fixture("native::set_event_bit(151); native::set_event_bit(150);");
    for changed in [&changed_data, &changed_code] {
        assert!(
            OperandProfiles::from_catalog(changed, Context::Field, &catalog)
                .entries
                .is_empty()
        );
        let result = decompile(changed, &definitions, Context::Field, &catalog);
        assert!(
            result
                .identities
                .iter()
                .all(|id| id.domain == "story::StoryFlag")
        );
        assert!(!result.source.contains("DebugLightningFlag"));
    }
}

#[test]
fn world_profiles_distinguish_two_destination_meanings_of_the_same_bit() {
    let bytes = fixture("native::set_event_bit(199); native::set_event_bit(199);");
    let definitions = definitions(
        "pub enum Field0300Flag { PietroInnReminderEnabled = 199 }",
        "pub enum Field0243Flag { PalmacostaCaravanReturnSelected = 199 }",
    );
    let mut catalog = entries(&bytes);
    for entry in &mut catalog {
        entry.host = Host::World;
        entry.value = 199;
    }
    catalog[0].domain = "story::Field0300Flag";
    catalog[1].domain = "story::Field0243Flag";
    for context in [Context::Unspecified, Context::World] {
        let result = decompile(&bytes, &definitions, context, &catalog);
        assert!(
            result
                .source
                .contains("story::Field0300Flag::PietroInnReminderEnabled")
        );
        assert!(
            result
                .source
                .contains("story::Field0243Flag::PalmacostaCaravanReturnSelected")
        );
        assert_eq!(result.identities[0].domain, "story::Field0300Flag");
        assert_eq!(result.identities[1].domain, "story::Field0243Flag");
    }
    for context in [
        Context::Field,
        Context::FieldScene(123),
        Context::Battle,
        Context::Skit,
    ] {
        let result = decompile(&bytes, &definitions, context, &catalog);
        assert!(
            result
                .identities
                .iter()
                .all(|id| id.domain == "story::StoryFlag")
        );
    }
}

#[test]
fn matching_hash_and_pc_still_require_the_exact_flag_signature_and_value() {
    let bytes = fixture(
        "native::set_event_bit(150); native::set_event_bit(150);
            native::set_event_bit(150); result = native::get_item_count(150);
            native::set_event_bit(memory::i32[0x0810]);",
    );
    let mut catalog = entries(&bytes);
    catalog[0].native = "clear_event_bit";
    catalog[1].parameter = "wrong_parameter";
    catalog[2].value = 151;
    catalog[3].native = "get_item_count";
    catalog[3].parameter = "item_id";
    let result = decompile(&bytes, &original_definitions(), Context::Field, &catalog);
    assert!(!result.source.contains("DebugLightningFlag"));
    assert!(result.source.contains("items::ItemId::Item150"));
    assert_eq!(
        result
            .identities
            .iter()
            .filter(|id| id.domain == "story::StoryFlag")
            .count(),
        3
    );
}
fn global_definitions(aliases: &str) -> Definitions {
    Definitions::from_sources(&BTreeMap::from([(
        "std::story".into(),
        format!(
            "script library; pub enum GlobalId {{ Ice = 42, Herb = 59 }}
             pub enum CelsiusPactStage {{ QuestPhase = 1000 }}
             pub enum ManaLeafHerbStage {{ HerbPhase = 1000 }} {aliases}"
        ),
    )]))
    .unwrap()
}

fn global_fixture() -> Vec<u8> {
    fixture(
        "result = (memory::i32[0x00E8] == 1000);
            result = (memory::i32[0x0810] = memory::i32[0x00E8]);
            result = (memory::i32[0x0810] == 1000);
            result = (memory::i32[0x00E8] == 1000);
            result = (memory::i32[0x012C] = 7);
            result = (memory::i32[0x012C] == 1000);",
    )
}

fn global_entries(bytes: &[u8]) -> Vec<Entry> {
    let digest = Sha256::digest(bytes).into();
    let mut counters = 0;
    let mut rooms = 0;
    symphonia_script::scenario::analyze(bytes)
        .unwrap()
        .instructions
        .values()
        .filter(|i| i.encoding.mnemonic == "load.s32")
        .filter(|i| match i.operand {
            0xe8 => {
                counters += 1;
                counters <= 2
            }
            0x12c => {
                rooms += 1;
                rooms == 1
            }
            _ => false,
        })
        .map(|i| Entry {
            digest,
            host: Host::Field,
            pc: i.pc,
            native: "memory::global_alias",
            parameter: "address",
            value: i.operand,
            domain: "story::PalmacostaGlobalId",
        })
        .collect()
}

#[test]
fn global_roles_keep_shared_words_and_copies_out_of_unrelated_quest_domains() {
    let bytes = global_fixture();
    let catalog = global_entries(&bytes);
    assert_eq!(catalog.len(), 3);
    for (aliases, expected) in [
        (
            "pub enum PalmacostaGlobalId { WarpBattleCount = 42, WarpRoomState = 59 }",
            Some("WarpBattleCount"),
        ),
        (
            "pub enum PalmacostaGlobalId { CustomCounter = 42, CustomRoom = 59 }",
            Some("CustomCounter"),
        ),
        (
            "pub enum PalmacostaGlobalId { MovedCounter = 43, MovedRoom = 60 }",
            None,
        ),
        ("", None),
    ] {
        let definitions = global_definitions(aliases);
        let result = decompile(&bytes, &definitions, Context::Field, &catalog);
        assert_eq!(
            result
                .source
                .matches("CelsiusPactStage::QuestPhase")
                .count(),
            1,
            "{}",
            result.source
        );
        assert_eq!(
            result
                .source
                .matches("ManaLeafHerbStage::HerbPhase")
                .count(),
            1
        );
        assert!(result.source.contains("memory::i32[0x0810] == 1000"));
        let uses: Vec<_> = result
            .identities
            .iter()
            .filter(|id| id.native == "memory::global_alias")
            .collect();
        assert_eq!(uses.len(), if expected.is_some() { 3 } else { 0 });
        if let Some(expected) = expected {
            assert!(result.source.contains(&format!(
                "globals[story::PalmacostaGlobalId::{expected}] == 1000"
            )));
        } else {
            assert!(
                result
                    .source
                    .contains("globals[story::GlobalId::Ice] == 1000")
            );
            assert!(!result.source.contains("PalmacostaGlobalId::"));
        }
    }
}

#[test]
fn global_roles_require_original_hash_host_word_width_address_and_parameter() {
    let bytes = global_fixture();
    let definitions = global_definitions("pub enum PalmacostaGlobalId { Counter = 42, Room = 59 }");
    let catalog = global_entries(&bytes);
    for context in [
        Context::Unspecified,
        Context::Field,
        Context::FieldScene(206),
    ] {
        let result = decompile(&bytes, &definitions, context, &catalog);
        assert_eq!(
            result
                .identities
                .iter()
                .filter(|id| id.native == "memory::global_alias")
                .count(),
            3
        );
    }
    for context in [Context::Battle, Context::Skit, Context::World] {
        let result = decompile(&bytes, &definitions, context, &catalog);
        assert!(!result.source.contains("PalmacostaGlobalId::"));
    }
    let mut changed = bytes.clone();
    *changed.last_mut().unwrap() ^= 1;
    assert!(
        !decompile(&changed, &definitions, Context::Field, &catalog)
            .source
            .contains("PalmacostaGlobalId::")
    );
    let profile = OperandProfiles::from_catalog(&bytes, Context::Field, &catalog);
    let analysis = symphonia_script::scenario::analyze(&bytes).unwrap();
    let instruction = analysis.instructions[&catalog[0].pc];
    assert!(profile.global_role(&instruction).is_some());
    let mut narrow = instruction;
    narrow.encoding = symphonia_script::scenario::Encoding::named("load.s16").unwrap();
    assert!(profile.global_role(&narrow).is_none());
    let mut other_address = instruction;
    other_address.operand += 4;
    assert!(profile.global_role(&other_address).is_none());
    let mut misplaced = catalog.clone();
    misplaced[0].pc += 1; // The operand word is not an instruction start.
    let result = decompile(&bytes, &definitions, Context::Field, &misplaced);
    let aliases: Vec<_> = result
        .identities
        .iter()
        .filter(|id| id.native == "memory::global_alias")
        .map(|id| id.pc)
        .collect();
    assert_eq!(aliases, [catalog[1].pc, catalog[2].pc]);

    let mut wrong = catalog.clone();
    wrong[0].parameter = "not_address";
    wrong[1].value += 4;
    wrong[2].native = "memory::load32";
    assert!(
        !decompile(&bytes, &definitions, Context::Field, &wrong)
            .source
            .contains("PalmacostaGlobalId::")
    );
}
fn flag_request_entries(bytes: &[u8]) -> Vec<Entry> {
    let digest = Sha256::digest(bytes).into();
    let analysis = symphonia_script::scenario::analyze(bytes).unwrap();
    analysis
        .instructions
        .values()
        .filter(|i| i.encoding.mnemonic == "load.s32" && i.operand == 0x810)
        .filter(|i| {
            analysis
                .instructions
                .get(&i.end_pc())
                .is_some_and(|lit| lit.encoding.mnemonic.starts_with("push.") && lit.operand == 150)
        })
        .map(|i| Entry {
            digest,
            host: Host::Field,
            pc: i.pc,
            native: "memory::flag_constant32",
            parameter: "0x810/0x10",
            value: 150,
            domain: "story::StoryFlag",
        })
        .collect()
}

#[test]
fn flag_request_constants_name_only_exact_profiled_assignments_and_selected_members() {
    let bytes = fixture(
        "result = (memory::i32[0x0810] = s32(150)); result = (memory::i32[0x0814] = 150);
            result = (memory::i32[0x0810] == 150); result = (memory::i32[0x0810] = 0);
            result = (memory::i16[0x0810] = 150); result = 150;",
    );
    let catalog = flag_request_entries(&bytes);
    assert_eq!(catalog.len(), 2); // assignment and comparison, only assignment is consumed
    for (member, expected) in [
        ("NamedFlag = 150", Some("NamedFlag")),
        ("ModFlag = 150", Some("ModFlag")),
        ("MovedFlag = 151", None),
        ("", None),
    ] {
        let definitions = Definitions::from_sources(&BTreeMap::from([(
            "std::story".into(),
            format!("script library;pub enum StoryFlag{{ {member} }}"),
        )]))
        .unwrap();
        let result = decompile(&bytes, &definitions, Context::Field, &catalog);
        let uses: Vec<_> = result
            .identities
            .iter()
            .filter(|id| id.native == "memory::flag_constant32")
            .collect();
        assert_eq!(uses.len(), usize::from(expected.is_some()));
        if let Some(name) = expected {
            assert!(result.source.contains(&format!(
                "memory::i32[0x0810] = s32(story::StoryFlag::{name})"
            )));
        } else {
            assert!(result.source.contains("memory::i32[0x0810] = s32(150)"));
        }
        for raw in [
            "memory::i32[0x0814] = 150",
            "memory::i32[0x0810] == 150",
            "memory::i32[0x0810] = 0",
            "memory::i16[0x0810] = 150",
            "result = 150;",
        ] {
            assert!(result.source.contains(raw), "{raw}\n{}", result.source);
        }
    }
}

#[test]
fn flag_request_profiles_require_hash_host_address_width_value_and_assignment() {
    let bytes = fixture(
        "result = (memory::i32[0x0810]=150);result = (memory::i32[0x0810]=150);result = (memory::i32[0x0810]=150);",
    );
    let catalog = flag_request_entries(&bytes);
    let defs = Definitions::from_sources(&BTreeMap::from([(
        "std::story".into(),
        "script library;pub enum StoryFlag{NamedFlag=150}".into(),
    )]))
    .unwrap();
    for context in [
        Context::Field,
        Context::FieldScene(493),
        Context::Unspecified,
    ] {
        assert_eq!(
            decompile(&bytes, &defs, context, &catalog)
                .identities
                .iter()
                .filter(|id| id.native == "memory::flag_constant32")
                .count(),
            3
        );
    }
    for context in [Context::Battle, Context::Skit, Context::World] {
        assert!(
            !decompile(&bytes, &defs, context, &catalog)
                .source
                .contains("StoryFlag::NamedFlag")
        );
    }
    let mut changed = bytes.clone();
    *changed.last_mut().unwrap() ^= 1;
    assert!(
        !decompile(&changed, &defs, Context::Field, &catalog)
            .source
            .contains("StoryFlag::NamedFlag")
    );
    let mut wrong = catalog.clone();
    wrong[0].parameter = "0x814/0x10";
    wrong[1].value = 151;
    wrong[2].native = "memory::constant32";
    assert!(
        !decompile(&bytes, &defs, Context::Field, &wrong)
            .source
            .contains("StoryFlag::NamedFlag")
    );
    let profiles = OperandProfiles::from_catalog(&bytes, Context::Field, &catalog);
    let a = symphonia_script::scenario::analyze(&bytes).unwrap();
    let load = a.instructions[&catalog[0].pc];
    let lit = a.instructions[&load.end_pc()];
    let calc = a.instructions[&lit.end_pc()];
    assert!(
        profiles
            .flag_constant_domain(&load, &lit, &calc, &defs)
            .is_some()
    );
    let mut narrow = load;
    narrow.encoding = symphonia_script::scenario::Encoding::named("load.s16").unwrap();
    assert!(
        profiles
            .flag_constant_domain(&narrow, &lit, &calc, &defs)
            .is_none()
    );
    let mut different = calc;
    different.operand = 0x20;
    assert!(
        profiles
            .flag_constant_domain(&load, &lit, &different, &defs)
            .is_none()
    );
    let mut separated = lit;
    separated.pc += 1;
    assert!(
        profiles
            .flag_constant_domain(&load, &separated, &calc, &defs)
            .is_none()
    );
}
