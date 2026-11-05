use super::*;
use crate::scenario::{Decompilation, compile, decode::decompile_with_profiles};
use Context::*;
use symphonia_script::{
    message::TextEncoding,
    scenario::{Encoding, analyze},
};

const ALIAS: &str = "memory::global_alias";
const FLAG: &str = "memory::flag_constant32";
const LIGHTNING: &str = "story::DebugLightningFlag";

fn story(source: &str) -> Definitions {
    let source = format!("script library; {source}");
    Definitions::from_sources(&BTreeMap::from([("std::story".into(), source)])).unwrap()
}

fn flags(lightning: &str, actors: &str) -> Definitions {
    let story =
        format!("script library; pub enum StoryFlag {{ Unrelated = 999 }} {lightning} {actors}");
    let items = "script library; pub enum ItemId { Item150 = 150 }";
    Definitions::from_sources(&BTreeMap::from([
        ("std::story".into(), story),
        ("std::items".into(), items.into()),
    ]))
    .unwrap()
}

fn debug_flags(lightning: &str, actors: &str, value: i32) -> Definitions {
    flags(
        &format!("pub enum DebugLightningFlag {{ {lightning} = {value} }}"),
        &format!("pub enum DebugActorSlotFlag {{ {actors} = {value} }}"),
    )
}

fn original() -> Definitions {
    debug_flags("BlueSelected", "Actor32InUse", 150)
}

fn compile_body(body: &str) -> Vec<u8> {
    let source = format!(
        "script scenario; code_base = 4;
            data {{ word(4); pc(entry); offset(auxiliary); word(0); }}
            task entry() {{ {body} end; }}
            auxiliary: data {{ hex(\"AABB\"); }}"
    );
    compile("profile", &source, &original()).unwrap()
}

#[derive(Clone)]
struct Fixture {
    bytes: Vec<u8>,
    entries: Vec<Entry>,
}

impl Fixture {
    // Record reviewed word PCs separately from the decoder. A change to its
    // instruction boundaries must not silently update the test's profile.
    fn new(
        body: &str,
        native: &'static str,
        parameter: &'static str,
        domain: &'static str,
        sites: &[(u32, i32)],
    ) -> Self {
        let bytes = compile_body(body);
        let digest = Sha256::digest(&bytes).into();
        let entries = sites
            .iter()
            .map(|&(pc, value)| Entry {
                digest,
                host: Host::Field,
                pc,
                native,
                parameter,
                value,
                domain,
            })
            .collect();
        Self { bytes, entries }
    }

    fn paired_flags(value: i32) -> Self {
        let body = format!("native::set_event_bit({value}); native::set_event_bit({value});");
        Self::new(
            &body,
            "set_event_bit",
            "bit",
            LIGHTNING,
            &[(4, value), (9, value)],
        )
    }

    fn globals() -> Self {
        // Only the first two counter reads and the first room read are aliases.
        Self::new(
            "result = (memory::i32[0x00E8] == 1000);
            result = (memory::i32[0x0810] = memory::i32[0x00E8]);
            result = (memory::i32[0x0810] == 1000);
            result = (memory::i32[0x00E8] == 1000);
            result = (memory::i32[0x012C] = 7);
            result = (memory::i32[0x012C] == 1000);",
            ALIAS,
            "address",
            "story::PalmacostaGlobalId",
            &[(0, 0xe8), (8, 0xe8), (24, 0x12c)],
        )
    }

    fn profiles(&self, context: Context) -> OperandProfiles {
        OperandProfiles::from_catalog(&self.bytes, context, &self.entries)
    }

    #[track_caller]
    fn render(&self, context: Context, definitions: &Definitions) -> Decompilation {
        let result = decompile_with_profiles(
            &self.bytes,
            definitions,
            context,
            self.profiles(context),
            TextEncoding::ShiftJis,
        )
        .unwrap();
        assert_eq!(
            compile("profile", &result.source, definitions).unwrap(),
            self.bytes,
            "{context:?}"
        );
        result
    }

    fn changed_data(&self) -> Self {
        let mut changed = self.clone();
        *changed.bytes.last_mut().unwrap() ^= 1;
        changed
    }

    #[track_caller]
    fn check_field(&self, defs: &Definitions, scene: u16, native: &str, marker: &str) {
        for context in [Unspecified, Field, FieldScene(scene)] {
            let result = self.render(context, defs);
            assert_eq!(uses(&result, native).count(), 3, "{native} in {context:?}");
        }
        for context in [World, Battle, Skit] {
            self.absent(context, defs, marker);
        }
        self.changed_data().absent(Field, defs, marker);
    }

    #[track_caller]
    fn absent(&self, context: Context, defs: &Definitions, marker: &str) {
        let result = self.render(context, defs);
        assert!(
            !result.source.contains(marker),
            "unexpected {marker} in {context:?}: {}",
            result.source
        );
    }

    #[track_caller]
    fn check_mismatches(
        &self,
        defs: &Definitions,
        parameter: &'static str,
        delta: i32,
        native: &'static str,
        marker: &str,
    ) {
        let mut wrong = self.clone();
        wrong.entries[0].parameter = parameter;
        wrong.entries[1].value += delta;
        wrong.entries[2].native = native;
        wrong.absent(Field, defs, marker);
    }
}

#[track_caller]
fn generic(result: &Decompilation) {
    for id in &result.identities {
        assert_eq!(id.domain, "story::StoryFlag", "{}", result.source);
    }
}

#[track_caller]
fn named(result: &Decompilation, names: &[&str]) {
    for name in names {
        assert!(
            result.source.contains(&format!("story::{name}")),
            "missing {name} in {}",
            result.source
        );
    }
}

fn uses<'a>(result: &'a Decompilation, native: &'a str) -> impl Iterator<Item = u32> + 'a {
    result
        .identities
        .iter()
        .filter(move |id| id.native == native)
        .map(|id| id.pc)
}

#[test]
fn identical_bits_get_operand_specific_names_from_the_supplied_definitions() {
    let mut case = Fixture::paired_flags(150);
    case.entries[1].domain = "story::DebugActorSlotFlag";
    let before = [
        "DebugLightningFlag::BlueSelected",
        "DebugActorSlotFlag::Actor32InUse",
    ];
    for context in [Unspecified, Field, FieldScene(123)] {
        named(&case.render(context, &original()), &before);
    }
    let renamed = debug_flags("ModdedBlueName", "ModdedActorName", 150);
    let result = case.render(Field, &renamed);
    named(
        &result,
        &[
            "DebugLightningFlag::ModdedBlueName",
            "DebugActorSlotFlag::ModdedActorName",
        ],
    );
    assert!(!result.source.contains("BlueSelected"));
    assert!(!result.source.contains("Actor32InUse"));
    for defs in [
        flags("", ""),
        debug_flags("DifferentValue", "DifferentValue", 151),
        flags(
            "pub enum UnrelatedLightningFlag { BlueSelected = 150 }",
            "pub enum UnrelatedActorFlag { Actor32InUse = 150 }",
        ),
    ] {
        let result = case.render(Field, &defs);
        generic(&result);
        assert!(result.identities.iter().all(|id| !id.symbolic));
    }
}

#[test]
fn any_binary_change_or_nonfield_host_disables_the_profile() {
    let case = Fixture::paired_flags(150);
    let defs = original();
    for context in [World, Battle, Skit] {
        generic(&case.render(context, &defs));
    }
    let mut code = case.clone();
    code.bytes = compile_body("native::set_event_bit(151); native::set_event_bit(150);");
    for changed in [case.changed_data(), code] {
        assert!(changed.profiles(Field).entries.is_empty());
        let result = changed.render(Field, &defs);
        generic(&result);
        assert!(!result.source.contains("DebugLightningFlag"));
    }
}

#[test]
fn world_profiles_distinguish_two_destination_meanings_of_the_same_bit() {
    let defs = flags(
        "pub enum Field0300Flag { PietroInnReminderEnabled = 199 }",
        "pub enum Field0243Flag { PalmacostaCaravanReturnSelected = 199 }",
    );
    let mut case = Fixture::paired_flags(199);
    for entry in &mut case.entries {
        entry.host = Host::World;
    }
    case.entries[0].domain = "story::Field0300Flag";
    case.entries[1].domain = "story::Field0243Flag";
    for context in [Unspecified, World] {
        let result = case.render(context, &defs);
        named(
            &result,
            &[
                "Field0300Flag::PietroInnReminderEnabled",
                "Field0243Flag::PalmacostaCaravanReturnSelected",
            ],
        );
        assert_eq!(result.identities[0].domain, "story::Field0300Flag");
        assert_eq!(result.identities[1].domain, "story::Field0243Flag");
    }
    for context in [Field, FieldScene(123), Battle, Skit] {
        generic(&case.render(context, &defs));
    }
}

#[test]
fn matching_hash_and_pc_still_require_the_exact_flag_signature_and_value() {
    let mut case = Fixture::new(
        "native::set_event_bit(150); native::set_event_bit(150);
            native::set_event_bit(150); result = native::get_item_count(150);
            native::set_event_bit(memory::i32[0x0810]);",
        "set_event_bit",
        "bit",
        LIGHTNING,
        &[(4, 150), (9, 150), (14, 150), (19, 150), (25, 150)],
    );
    case.entries[0].native = "clear_event_bit";
    case.entries[1].parameter = "wrong_parameter";
    case.entries[2].value = 151;
    case.entries[3].native = "get_item_count";
    case.entries[3].parameter = "item_id";
    let result = case.render(Field, &original());
    assert!(!result.source.contains("DebugLightningFlag"));
    assert!(result.source.contains("items::ItemId::Item150"));
    let flags = result
        .identities
        .iter()
        .filter(|id| id.domain == "story::StoryFlag");
    assert_eq!(flags.count(), 3);
}

fn global_definitions(aliases: &str) -> Definitions {
    story(&format!(
        "pub enum GlobalId {{ Ice = 42, Herb = 59 }}
             pub enum CelsiusPactStage {{ QuestPhase = 1000 }}
             pub enum ManaLeafHerbStage {{ HerbPhase = 1000 }} {aliases}"
    ))
}

#[test]
fn global_roles_keep_shared_words_and_copies_out_of_unrelated_quest_domains() {
    let case = Fixture::globals();
    assert_eq!(case.profiles(Field).entries.len(), 3);
    for (aliases, expected) in [
        (
            "WarpBattleCount = 42, WarpRoomState = 59",
            Some("WarpBattleCount"),
        ),
        ("CustomCounter = 42, CustomRoom = 59", Some("CustomCounter")),
        ("MovedCounter = 43, MovedRoom = 60", None),
        ("", None),
    ] {
        let alias_enum = if aliases.is_empty() {
            String::new()
        } else {
            format!("pub enum PalmacostaGlobalId {{ {aliases} }}")
        };
        let result = case.render(Field, &global_definitions(&alias_enum));
        let source = &result.source;
        for stage in [
            "CelsiusPactStage::QuestPhase",
            "ManaLeafHerbStage::HerbPhase",
        ] {
            assert_eq!(source.matches(stage).count(), 1, "{source}");
        }
        assert!(source.contains("memory::i32[0x0810] == 1000"));
        assert_eq!(
            uses(&result, ALIAS).count(),
            if expected.is_some() { 3 } else { 0 }
        );
        if let Some(name) = expected {
            assert!(source.contains(&format!(
                "globals[story::PalmacostaGlobalId::{name}] == 1000"
            )));
        } else {
            assert!(source.contains("globals[story::GlobalId::Ice] == 1000"));
            assert!(!source.contains("PalmacostaGlobalId::"));
        }
    }
}

#[test]
fn global_roles_require_original_hash_host_word_width_address_and_parameter() {
    let case = Fixture::globals();
    let defs = global_definitions("pub enum PalmacostaGlobalId { Counter = 42, Room = 59 }");
    case.check_field(&defs, 206, ALIAS, "PalmacostaGlobalId::");
    let profile = case.profiles(Field);
    let analysis = analyze(&case.bytes).unwrap();
    let instruction = analysis.instructions[&case.entries[0].pc];
    assert!(profile.global_role(&instruction).is_some());
    let mut narrow = instruction;
    narrow.encoding = Encoding::named("load.s16").unwrap();
    assert!(profile.global_role(&narrow).is_none());
    let mut other = instruction;
    other.operand += 4;
    assert!(profile.global_role(&other).is_none());

    let mut misplaced = case.clone();
    misplaced.entries[0].pc += 1; // An operand word cannot start an instruction.
    let result = misplaced.render(Field, &defs);
    assert_eq!(uses(&result, ALIAS).collect::<Vec<_>>(), [8, 24]);
    case.check_mismatches(
        &defs,
        "not_address",
        4,
        "memory::load32",
        "PalmacostaGlobalId::",
    );
}

#[test]
fn flag_request_constants_name_only_exact_profiled_assignments_and_selected_members() {
    let case = Fixture::new(
        "result = (memory::i32[0x0810] = s32(150)); result = (memory::i32[0x0814] = 150);
            result = (memory::i32[0x0810] == 150); result = (memory::i32[0x0810] = 0);
            result = (memory::i16[0x0810] = 150); result = 150;",
        FLAG,
        "0x810/0x10",
        "story::StoryFlag",
        &[(0, 150), (13, 150)],
    );
    // Both assignment and comparison are profiled. Only the assignment consumes a flag.
    assert_eq!(case.profiles(Field).entries.len(), 2);
    for (member, expected) in [
        ("NamedFlag = 150", Some("NamedFlag")),
        ("ModFlag = 150", Some("ModFlag")),
        ("MovedFlag = 151", None),
        ("", None),
    ] {
        let defs = story(&format!("pub enum StoryFlag{{ {member} }}"));
        let result = case.render(Field, &defs);
        assert_eq!(uses(&result, FLAG).count(), usize::from(expected.is_some()));
        let assigned = expected.map_or("150".to_string(), |name| {
            format!("story::StoryFlag::{name}")
        });
        for raw in [
            &format!("memory::i32[0x0810] = s32({assigned})"),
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
    let case = Fixture::new(
        &"result = (memory::i32[0x0810]=150);".repeat(3),
        FLAG,
        "0x810/0x10",
        "story::StoryFlag",
        &[(0, 150), (6, 150), (12, 150)],
    );
    let defs = story("pub enum StoryFlag{NamedFlag=150}");
    case.check_field(&defs, 493, FLAG, "StoryFlag::NamedFlag");
    case.check_mismatches(
        &defs,
        "0x814/0x10",
        1,
        "memory::constant32",
        "StoryFlag::NamedFlag",
    );
    let profiles = case.profiles(Field);
    let a = analyze(&case.bytes).unwrap();
    let load = a.instructions[&case.entries[0].pc];
    let lit = a.instructions[&load.end_pc()];
    let calc = a.instructions[&lit.end_pc()];
    let domain = |load, lit, calc| profiles.flag_constant_domain(&load, &lit, &calc, &defs);
    assert!(domain(load, lit, calc).is_some());
    let mut narrow = load;
    narrow.encoding = Encoding::named("load.s16").unwrap();
    let mut different = calc;
    different.operand = 0x20;
    let mut separated = lit;
    separated.pc += 1;
    assert!(domain(narrow, lit, calc).is_none());
    assert!(domain(load, lit, different).is_none());
    assert!(domain(load, separated, calc).is_none());
}
