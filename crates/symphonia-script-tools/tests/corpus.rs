//! Cross-check the GQSEAF script corpus against the game's original operands.
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::PathBuf,
};
use symphonia_script::{
    NativeCall, Op, Program, message, scenario::calls, semantics::NativeRegistry,
};
use symphonia_script_compiler::scenario::{self, Context, Definitions, MessageIdentityUse};

#[allow(dead_code)]
#[path = "../examples/support/mod.rs"]
mod support;

fn corpus() -> PathBuf {
    std::env::var_os("RESONANCE_TEST_SCENARIO_INPUTS")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../local/scenario-inputs")
        })
}

fn check_message_operands(
    bytes: &[u8],
    identities: &[MessageIdentityUse],
    registry: &NativeRegistry,
) {
    if identities.is_empty() {
        return;
    }
    let auxiliary = symphonia_script::scenario::parse_header(bytes)
        .unwrap()
        .auxiliary_offset();
    let region = &bytes[auxiliary..];
    let table = message::offset_table(region).unwrap().unwrap();
    let ranges = message::source_ranges(region, &table).controls;
    let mut decoded = BTreeMap::new();
    for id in identities {
        let span = ranges
            .iter()
            .find(|r| {
                r.opcode == id.control
                    && auxiliary + r.bytes.start < id.byte_offset
                    && id.byte_offset < auxiliary + r.bytes.end
            })
            .unwrap();
        let start = auxiliary + span.bytes.start + 1;
        let expression = &bytes[start..auxiliary + span.bytes.end];
        let offset = id.byte_offset - start;
        assert!(offset.is_multiple_of(2));
        let pc = (offset / 2) as u32;
        let (program, analysis) = decoded.entry(expression).or_insert_with(|| {
            let mut wrapper = vec![0, 4, 0, 0, 0, 0, 0, 0];
            wrapper.extend_from_slice(expression);
            Program::decode_with_analysis(&wrapper).unwrap()
        });
        let (operation, _) = program.instruction(pc).unwrap();
        if id.native == "message::value" {
            assert_eq!(operation, Op::Calculate(0), "{id:?}");
            assert_eq!(
                message::Expression::from_native(expression).unwrap(),
                message::Expression::Constant(id.value),
                "{id:?}"
            );
            let domain = match (id.control, id.value) {
                (1, 999999) => "scenario::ActorSelector",
                (1, _) => "characters::CharacterId",
                (4, _) => "items::ItemId",
                (9, -1 | 0) => "scenario::VoiceControl",
                (9, _) => "resources::VoiceArchiveReference",
                (17, _) => "characters::TitleId",
                (18, _) => "techniques::TechniqueId",
                _ => panic!("unexpected control {id:?}"),
            };
            assert_eq!(id.domain, domain);
        } else {
            let native = registry.get_by_name(&id.native).unwrap();
            assert_eq!(operation, Op::Native(native.opcode));
            let index = native
                .arguments
                .iter()
                .position(|name| name == &id.parameter)
                .unwrap();
            let values =
                calls::decoded_arguments(analysis, NativeCall::from_opcode(native.opcode).unwrap())
                    .unwrap();
            assert_eq!(values[&pc][index], Some(id.value), "{id:?}");
        }
    }
}

#[test]
#[ignore = "requires the original GQSEAF .ssb corpus at RESONANCE_TEST_SCENARIO_INPUTS"]
fn original_items_flags_and_dialogue_keep_their_reviewed_operand_meanings() {
    let root = corpus();
    let paths = support::files(&root, "ssb").expect("read original GQSEAF scenarios");
    let definitions = Definitions::from_sources(&resonance_script_content::modules()).unwrap();
    let registry = NativeRegistry::gqseaf();
    let (mut bytes, mut item_uses, mut message_item_uses, mut message_uses) = (0, 0, 0, 0);
    let (mut debug_flag_uses, mut invalid_property_uses) = (0, 0);
    let mut items = BTreeSet::new();
    let mut debug_flags = BTreeSet::new();
    let mut unnamed_flags = BTreeSet::new();
    for path in &paths {
        let relative = path.strip_prefix(&root).unwrap();
        let input = relative.to_str().unwrap().replace('\\', "/");
        let input = input.as_str();
        let original = fs::read(path).unwrap();
        let result =
            scenario::decompile_with_context(&original, &definitions, Context::from_path(relative))
                .unwrap_or_else(|error| panic!("{input}: {error}"));
        assert_eq!(
            scenario::compile(input, &result.source, &definitions).unwrap(),
            original,
            "{input}"
        );
        bytes += original.len();
        message_uses += result.message_identities.len();
        check_message_operands(&original, &result.message_identities, &registry);
        for identity in &result.identities {
            if identity.domain == "items::ItemId" {
                assert!(
                    identity.symbolic && !identity.partial_mask,
                    "{input}: {identity:?}"
                );
                items.insert(identity.value);
                item_uses += 1;
            }
            if identity.domain.starts_with("story::")
                && identity.domain.ends_with("Flag")
                && !identity.symbolic
            {
                assert_eq!(identity.domain, "story::StoryFlag", "{input}: {identity:?}");
                unnamed_flags.insert((input.to_owned(), identity.pc, identity.value));
            }
        }
        for identity in &result.message_identities {
            if identity.domain == "items::ItemId" {
                assert!(
                    identity.symbolic && !identity.partial_mask,
                    "{input}: {identity:?}"
                );
                items.insert(identity.value);
                message_item_uses += 1;
            }
            if identity.symbolic {
                continue;
            }
            match identity.domain.as_str() {
                "story::StoryFlag" => {
                    assert_eq!(input, "fields/field-debug-menu/scripts/scenario.ssb");
                    assert_eq!(identity.native, "test_event_bit");
                    assert!((0..1000).contains(&identity.value));
                    debug_flags.insert(identity.value);
                    debug_flag_uses += 1;
                }
                "scenario::ActorProperty" => {
                    assert!([519, 520, 521].iter().any(|field| input
                        == format!("fields/ymir-forest-{field:04}/scripts/scenario.ssb")));
                    assert_eq!(identity.native, "get_actor_property");
                    assert_eq!(identity.value, 999999);
                    invalid_property_uses += 1;
                }
                _ => panic!("unreviewed unnamed message identity in {input}: {identity:?}"),
            }
        }
    }
    // These original instructions retain numeric operands because their
    // scene-specific set-state meanings have not been established. Equal bits
    // in other fields do not justify transferring those fields' aliases.
    let expected = [
        ("altessas-house-0138", 0x5e93, 199),
        ("altessas-house-0139", 0x72cb, 198),
        ("flanoir-0317", 0x44b3, 171),
        ("heimdall-0482", 0x4ba, 191),
        ("heimdall-0482", 0x4c4, 191),
        ("heimdall-0482", 0x4cb, 192),
        ("heimdall-0482", 0x4d5, 192),
        ("heimdall-0482", 0x4dc, 193),
        ("heimdall-0482", 0x4e6, 193),
        ("tethealla-base-0254", 0x2a99, 152),
        ("tethealla-base-0254", 0x2a9e, 153),
        ("tethealla-base-0254", 0x2ac7, 152),
        ("tethealla-base-0254", 0x2acc, 153),
        ("tower-of-salvation-0502", 0xf47, 155),
        ("tower-of-salvation-0502", 0xf79, 155),
    ]
    .map(|(field, pc, value)| (format!("fields/{field}/scripts/scenario.ssb"), pc, value))
    .into_iter()
    .collect();
    assert_eq!(unnamed_flags, expected);
    // Uncorrected CAB scenario sections, before importer gameplay fixes append code.
    assert_eq!((paths.len(), bytes), (953, 17_811_347));
    assert_eq!(
        (items.len(), item_uses, message_item_uses),
        (350, 7692, 4401)
    );
    assert_eq!((debug_flags.len(), debug_flag_uses), (341, 366));
    assert_eq!(invalid_property_uses, 12);
    assert_eq!(message_uses, 38_373);
}

#[test]
#[ignore = "requires the original GQSEAF .ssb corpus at RESONANCE_TEST_SCENARIO_INPUTS"]
fn reviewed_operand_sites_match_the_original_scripts_and_host() {
    let root = corpus();
    let definitions = Definitions::from_sources(&resonance_script_content::modules()).unwrap();
    let mut scripts = BTreeMap::new();
    let profiles =
        include_str!("../../symphonia-script-compiler/data/scenario-operand-domains.tsv");
    for line in profiles.lines().skip(1) {
        let [_, _, pc, native, param, value, domain, input]: [&str; 8] =
            line.split('\t').collect::<Vec<_>>().try_into().unwrap();
        let data = scripts.entry(input).or_insert_with(|| {
            let path = root.join(input);
            support::regular(&path).unwrap();
            scenario::decompile_with_context(
                &fs::read(path).unwrap(),
                &definitions,
                Context::from_path(input.as_ref()),
            )
            .unwrap()
        });
        let pc = u32::from_str_radix(pc.strip_prefix("0x").unwrap(), 16).unwrap();
        let mut value: i32 = value.parse().unwrap();
        let parameter = if native == "memory::global_alias" {
            // A published global identity names the word index; its instruction loads the byte address.
            let address = format!("{value:#x}");
            value = (value - 0x40) / 4;
            address
        } else {
            param.to_owned()
        };
        assert!(
            data.identities.iter().any(|id| id.pc == pc
                && id.native == native
                && id.parameter == parameter
                && id.value == value
                && id.domain == domain
                && id.symbolic
                && !id.partial_mask),
            "missing original operand {line}"
        );
    }
    assert!(!scripts.is_empty());
}
