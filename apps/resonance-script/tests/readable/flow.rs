use crate::*;

const BATTLE_REQUEST: &str = "result = native::start_battle_simple(4, 13, 1);";
const CAPTURE_STORY: &str = "result = (memory::i32[0x0810] = globals[story::GlobalId::Story]);";
const CHECK_STORY: &str = "memory::i32[0x0810] == 1304000";
const CHECK_BATTLE: &str = "memory::i32[0x0024] == 2";

#[test]
fn calculator_result_survives_a_jump_and_preserves_expression_order() {
    let result = render_plain(
        "result = native::random_mod(8);
        goto check;
        check:
        if (result) {
            native::discard_value(result);
            result = (memory::i32[0x0810] = (-(3) - (-2 - 1)));
            result = (memory::i32[0x0810])++;
        }",
    )
    .shows(&[
        "result = native::random_mod(divisor: 8);",
        "if (result) {",
        "native::discard_value(value: result);",
        "memory::i32[0x0810] = -(3) - (-2 - 1);",
        "memory::i32[0x0810]++;",
    ])
    .omits(&["eval ", "result = memory::"]);
    assert_eq!(result.intrinsic_instructions, 0);
    assert_ne!(
        compile_body("native::random_mod(8);"),
        compile_body("result = native::random_mod(8);")
    );
}

#[test]
fn original_loop_and_shared_exit_jumps_survive_structured_source() {
    render_plain(
        "start: result = memory::i32[0x808] < 4;
        goto check;
        exit: goto done;
        check: if_false (result) goto exit;
        goto body;
        leave: goto increment;
        body: if_false (memory::i32[0x810]) goto alternate;
        goto leave;
        goto increment;
        alternate: native::discard_value(1);
        increment: memory::i32[0x808]++;
        goto start;
        done: if_false (memory::i32[0x814]) goto after;
        return;
        goto after;
        after: native::discard_value(2);",
    )
    .shows(&["loop while (", "block {", "break;", "} else {", "};"])
    .omits(&["goto ", "unused_", "if_false", "else {}"]);
    assert_ne!(
        compile_body("if (1) { return; };"),
        compile_body("if (1) { return; }")
    );
    // Asgard has a retained jump directly to the instruction between a
    // calculation and its loop test. The jump still needs a relocatable label.
    render_plain(
        "start: result = 1;
        recheck: goto check;
        exit: goto done;
        check: if_false (result) goto exit;
        goto start;
        goto recheck;
        goto start;
        done: native::discard_value(2);",
    )
    .shows(&["L_0002:", "goto L_0002;"]);
}

#[test]
fn counted_loop_skips_first_update_and_switch_falls_through_to_the_next_body() {
    let bytes = compile_body(
        "memory::i32[0x0808] = 4;
        start: goto test;
        stop: goto done;
        test: if_false (memory::i32[0x0808] > 0) goto stop;
        goto body;
        step: memory::i32[0x0808]--;
        goto start;
        body: goto check;
        leave: goto advance;
        check: if_false (memory::i32[0x0808] == 4) goto range;
        native::discard_value(1);
        goto selected;
        range: if_false (memory::i32[0x0808] >= 1) goto otherwise;
        if_false (memory::i32[0x0808] <= 2) goto otherwise;
        selected: native::discard_value(2);
        goto leave;
        otherwise: goto stop;
        advance: goto step;
        done: native::discard_value(3);",
    );
    render(Unspecified, &bytes)
        .shows(&[
            "for (memory::i32[0x0808] = 4; memory::i32[0x0808] > 0; memory::i32[0x0808]--) {",
            "switch {",
            "case (memory::i32[0x0808] == 4) {",
            "case (memory::i32[0x0808] >= 1) when (memory::i32[0x0808] <= 2) {",
            "break;",
            "default {",
            "break 2;",
        ])
        .omits(&["goto ", "if_false"]);
}

fn check_barriers(producer: &str, comparison: &str, origin: &str, barriers: &[&str]) {
    for barrier in barriers {
        let body = format!("{producer} {barrier} result = ({comparison});");
        let text = source(&body).replace("auxiliary:", "task barrier() { return; }\nauxiliary:");
        let bytes = assemble("barrier", &text);
        let result = render(Unspecified, &bytes).shows(&[comparison]);
        assert!(
            result.ids().all(|id| id.native != origin),
            "crossed {barrier}: {}",
            result.source
        );
    }
}

fn external_entry(producer: &str, comparison: &str) -> Rendering {
    let text = format!(
        "script scenario; use std::story; code_base = 10;
        data {{ word(10); pc(entry); word(0); word(1); dword(1); dword(2000); pc32(event); }}
        task entry() {{ {producer} goto event; }}
        task event() {{ result = ({comparison}); end; }}"
    );
    let bytes = assemble("external-entry", &text);
    render(Unspecified, &bytes)
}

#[test]
fn readable_calls_preserve_operand_effects_and_only_name_proven_values() {
    for (member, expected) in [
        (
            "ModResume = 123,",
            "defeat_policy: battle::BattleDefeatPolicy::ModResume",
        ),
        ("", "defeat_policy: 123"),
    ] {
        let definitions = ModuleEdits::default()
            .replace_members("std::battle", &[("ResumeEventEncoded123 = 123,", member)]);
        for (barrier, outcome) in [
            ("", "memory::i32[0x0024] == battle::BattleOutcome::Victory"),
            (
                "result = (memory::i8[0x0025] = 0);",
                "memory::i32[0x0024] == 2",
            ),
            ("call clear;", "memory::i32[0x0024] == 2"),
        ] {
            let source = format!(
                r#"script scenario;
                code_base = 4;
                data {{ word(4); pc(entry); offset(extra); word(0); }}
                pub task entry() {{
                    native::play_sound_simple(sound_id: u16(189), pan_offset: (memory::i32[0x0810])++);
                    native::play_sound(385, pan_offset: s16(-2), volume: (80 + 10), binding_index: u16(1));
                    result = native::start_enemy_battle(200, 123);
                    result = native::start_battle_simple(4, 13, 1);
                    {barrier}
                    result = (memory::i32[0x0024] == 2);
                    end;
                }}
                task clear() {{ return; }}
                extra: data {{ hex("00112233AB"); }}"#
            );
            let bytes = scenario::compile("battle", &source, &definitions).unwrap();
            render_with(Unspecified, &bytes, &definitions).shows(&[
                expected,
                outcome,
                "pan_offset: memory::i32[0x0810]++",
                "pan_offset: s16(-2)",
                "volume: 80 + 10",
                "binding_index: u16(1)",
            ]);
        }
    }
}

#[test]
fn every_battle_entry_api_establishes_the_same_result_origin() {
    for request in [
        "result = native::start_enemy_battle(200, 1);",
        BATTLE_REQUEST,
        "result = native::start_battle(4, 13, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0);",
    ] {
        render_plain(&format!("{request} result = (memory::i32[0x0024] == 3);"))
            .shows(&["battle::BattleOutcome::Defeat"]);
    }
}

#[test]
fn battle_outcomes_name_proven_results_and_copies_without_typing_the_shared_word() {
    let body = format!(
        "{BATTLE_REQUEST} result = (memory::i32[0x0024] == u16(3));
        result = (memory::i32[0x0810] = memory::i32[0x0024]);
        result = (memory::i32[0x0024] = 2);
        result = (memory::i32[0x0810] == s32(2));
        result = (memory::i32[0x0024] == 3); result = (memory::i32[0x0020] == 2);
        result = (memory::i16[0x0810] == 2); result = 3;"
    );
    let result = render_plain(&body).shows(&[
        "memory::i32[0x0024] == u16(battle::BattleOutcome::Defeat)",
        "memory::i32[0x0810] == s32(battle::BattleOutcome::Victory)",
        "memory::i32[0x0024] = 2",
        "memory::i32[0x0024] == 3",
        "memory::i32[0x0020] == 2",
        "memory::i16[0x0810] == 2",
        "result = 3;",
    ]);
    result.calls("memory::battle_outcome", 2);

    render_plain("result = (native::start_battle_simple(4, 13, 1) == 2);")
        .shows(&["battle::BattleOutcome::Victory"]);
}

#[test]
fn battle_result_proofs_stop_at_calls_aliases_arithmetic_and_unknown_producers() {
    check_barriers(
        BATTLE_REQUEST,
        CHECK_BATTLE,
        "memory::battle_outcome",
        &[
            "native::discard_value(0);",
            "call barrier;",
            "result = (memory::i8[0x0025] = 0);",
            "result = (memory::i16[0x0023] = 0);",
            "result = (memory::i32[0x0900][memory::i32[0x0904]] = 0);",
            "result = ++(memory::i32[0x0024]);",
            "result = (memory::i32[0x0024] += 0);",
            "result = (memory::i32[0x0024] = 2);",
        ],
    );
    render_plain("result = (memory::i32[0x0024] == 3);").omits(&["BattleOutcome::"]);
}

#[test]
fn battle_result_joins_loops_and_external_entries_require_every_path_to_agree() {
    let request = BATTLE_REQUEST;
    let victory = "battle::BattleOutcome::Victory";
    for (body, named) in [
        (branch(request, request), true),
        (
            branch(request, "result = (memory::i32[0x0024] = 2);"),
            false,
        ),
        (repeat("", request), false),
        (repeat(request, "result = --(memory::i32[0x0900]);"), true),
        (
            repeat(request, "result = (memory::i32[0x0024] = 0);"),
            false,
        ),
    ] {
        compare(&body, CHECK_BATTLE).contains(victory, named);
    }
    external_entry(request, CHECK_BATTLE).occurrences(victory, 0);
}

fn branch(left: &str, right: &str) -> String {
    format!("if (memory::i32[0x0900]) {{ {left} }} else {{ {right} }}")
}
fn repeat(initial: &str, body: &str) -> String {
    format!("{initial} while (memory::i32[0x0900]) {{ {body} }}")
}
fn compare(body: &str, test: &str) -> Rendering {
    render_plain(&format!("{body} result = ({test});"))
}

#[test]
fn global_snapshots_require_agreeing_paths_and_a_stable_loop_fixed_point() {
    let capture = CAPTURE_STORY;
    let joined = branch(capture, capture);
    let stable = repeat(&joined, "result = (memory::i32[0x0900] -= 1);");
    compare(&stable, CHECK_STORY)
        .has("memory::i32[0x0810] == story::StoryStage::FirstAngelNightCampPending");
    let other = "result = (memory::i32[0x0810] = globals[story::GlobalId::WaterSealProgress]);";
    for body in [
        branch(capture, other),
        format!("if (memory::i32[0x0900]) {{ {capture} }}"),
        repeat(capture, "result = (memory::i32[0x0810] = 0);"),
    ] {
        let result = compare(&body, CHECK_STORY);
        result.has(CHECK_STORY);
        result.calls("memory::snapshot32", 0);
    }
}

#[test]
fn global_snapshots_stop_at_aliasing_writes_calls_and_changed_values() {
    check_barriers(
        CAPTURE_STORY,
        CHECK_STORY,
        "memory::snapshot32",
        &[
            "native::discard_value(0);",
            "call barrier;",
            "result = (memory::i8[0x0811] = 0);",
            "result = (memory::i16[0x080f] = 0);",
            "result = (memory::i32[0x0900][memory::i32[0x0a00]] = 0);",
            "result = ++(memory::i32[0x0810]);",
            "result = ((memory::i32[0x0810] + 1) = 0);",
            "result = (memory::i32[0x0810] = (memory::i32[0x0810] + 1));",
        ],
    );
}

#[test]
fn global_snapshots_keep_captured_domains_after_source_and_unrelated_writes() {
    let result = render_plain(
        "result = (memory::i32[0x0810] = globals[story::GlobalId::Story]);
        result = (globals[story::GlobalId::Story] = 1305000);
        result = (memory::i8[0x0814] = 0);
        result = (memory::i32[0x0810] == 1304000);
        result = (memory::i32[0x0818] = globals[story::GlobalId::ColetteAngelProgress]);
        result = (memory::i32[0x0818] == 301);
        result = (memory::i32[0x0820] = globals[story::GlobalId::WindSealProgress]);
        result = (memory::i32[0x0820] == s32(21000));
        result = (memory::i32[0x0824] = globals[story::GlobalId::WaterSealProgress]);
        result = (memory::i32[0x0824] == 21000);",
    )
    .shows(&[
        "memory::i32[0x0810] == story::StoryStage::FirstAngelNightCampPending",
        "memory::i32[0x0818] == story::ColetteAngelStage::FourthSealNightComplete",
        "memory::i32[0x0820] == s32(story::WindSealStage::SealReleaseConversationComplete)",
        "memory::i32[0x0824] == story::WaterSealStage::SealReleaseConversationComplete",
    ]);
    result.calls("memory::snapshot32", 4);
}

#[test]
fn global_snapshots_do_not_leak_into_external_event_entries_or_callees() {
    let result = external_entry(CAPTURE_STORY, CHECK_STORY);
    result.calls("memory::snapshot32", 0);
    let text = source(
        "result = (memory::i32[0x0810] = globals[story::GlobalId::Story]); call barrier;
        result = (memory::i32[0x0810] == 1304000);",
    )
    .replace(
        "auxiliary:",
        "task barrier() { result = (memory::i32[0x0810] == 1304000); return; }\nauxiliary:",
    );
    let bytes = assemble("callee", &text);
    let result = render(Unspecified, &bytes);
    result.calls("memory::snapshot32", 0);
}

#[test]
fn copied_item_and_flag_literals_gain_names_without_folding_memory_reads() {
    let result = render_plain(
        "result = (memory::i32[0x0808] = u16(115));
        result = (memory::i32[0x080c] = memory::i32[0x0808]);
        result = native::get_item_count(memory::i32[0x080c]);
        result = (memory::i32[0x0810] = s16(104));
        native::set_event_bit(memory::i32[0x0810]);",
    )
    .shows(&[
        "memory::i32[0x0808] = u16(items::ItemId::Kirima)",
        "memory::i32[0x080C] = memory::i32[0x0808]",
        "get_item_count(item_id: memory::i32[0x080C])",
        "memory::i32[0x0810] = s16(story::StoryFlag::ManualMovementLearned)",
        "set_event_bit(bit: memory::i32[0x0810])",
    ]);
    result.matching(2, |id| id.native == "memory::copy" && id.symbolic);
}

#[test]
fn calculated_ids_copied_to_memory_retain_their_calculator_encoding() {
    render_plain(
        "result = (memory::i32[0x0808] = (110 + 5));
        result = native::get_item_count(memory::i32[0x0808]);
        result = (memory::i32[0x0810] = -(s16(-104)));
        native::set_event_bit(memory::i32[0x0810]);",
    )
    .shows(&[
        "encoded(items::ItemId::Kirima, 110 + 5)",
        "encoded(story::StoryFlag::ManualMovementLearned, -s16(-104))",
    ]);
}

#[test]
fn copied_identities_do_not_cross_a_script_call_or_fold_memory_based_arithmetic() {
    let text = source(
        "result = (memory::i32[0x0808] = 115);
        call barrier;
        result = native::get_item_count(memory::i32[0x0808]);
        result = (memory::i32[0x0810] = (memory::i32[0x0808] + 1));
        result = native::get_item_count(memory::i32[0x0810]);",
    )
    .replace("auxiliary:", "task barrier() { return; }\nauxiliary:");
    let bytes = assemble("call-barrier", &text);
    render(Unspecified, &bytes).omits(&["items::ItemId::"]);
}

#[test]
fn copied_identities_stop_at_aliasing_writes_calls_and_control_flow() {
    for barrier in [
        "native::discard_value(0);",
        "if (memory::i32[0x0900]) { result = 1; }",
        "result = (memory::i8[0x0809] = 7);",
        "result = (memory::i32[0x0900][memory::i32[0x0a00]] = 0);",
        "result = ++(memory::i32[0x0808]);",
        "result = (memory::i32[0x0808] = 116);",
    ] {
        let result = render_plain(&format!(
            "result = (memory::i32[0x0808] = 115); {barrier}
            result = native::get_item_count(memory::i32[0x0808]);"
        ))
        .omits(&["ItemId::Kirima"]);
        if barrier.contains("= 116") {
            result.has("ItemId::Amango");
        }
    }
}

#[test]
fn one_copied_literal_used_in_different_identity_domains_stays_numeric() {
    render_plain("result = (memory::i32[0x0808] = 104);
        result = native::change_item_count(memory::i32[0x0808], native::test_event_bit(memory::i32[0x0808]));").omits(&["StoryFlag::ManualMovementLearned", "items::ItemId::"]);
}

#[test]
fn skit_portrait_contexts_include_pure_children_but_reject_overlapping_or_unknown_writes() {
    use binary::calls;
    use symphonia_script::NativeCall::CreatePortrait;

    fn portrait(slot: &str) -> String {
        format!(
            "native::create_portrait(s32(0), {slot}, {}s32(0));",
            "s32(0), ".repeat(10)
        )
    }
    let clobber = |yes| {
        if yes {
            "result = native::configure_session(s32(0), s32(0));"
        } else {
            ""
        }
    };
    let fixture = |address: u16, unknown: bool| {
        let draw = portrait("memory::i32[0x100][2]");
        let action = clobber(unknown);
        assemble(
            "portrait",
            &format!(
                r#"script scenario;
            events {{ entry main; on 2(7) => subtitle; auxiliary text; }}
            task main() {{
                memory::i32[0x100][2] = native::load_portrait(s32(0xd0000));
                result = native::spawn_event(s32(7));
                native::yield_command(s32(0), s32(1));
                {draw}
                end;
            }}
            task subtitle() {{
                memory::i8[{address}] = 0;
                native::set_skit_subtitle(s32(0), s32(0), s32(line));
                {action}
                end;
            }}
            text: messages32 {{ line = j"X\0"; }}"#
            ),
        )
    };
    let resource = |source: &[u8]| {
        let analysis = binary::Analysis::decode(source).unwrap();
        let messages = analysis.messages().unwrap();
        let [calls] =
            calls::skit_selectors(&analysis, &messages, [(CreatePortrait, None)]).unwrap();
        calls.values().next().unwrap()[1]
    };
    let source = fixture(0x23, false);
    let conservative = calls::arguments(&source, CreatePortrait).unwrap();
    assert_eq!(conservative.values().next().unwrap()[1], None);
    assert_eq!(resource(&source), Some(0xd0000));
    for source in [fixture(0x109, false), fixture(0x23, true)] {
        assert_eq!(resource(&source), None);
    }
    // The helper sees only facts identical on both branches, including loops.
    for (other, overwrite) in [(0xd0000, false), (0xd0001, false), (0xd0000, true)] {
        let draw = portrait("memory::i32[0x108]");
        let action = clobber(overwrite);
        let source = format!(
            r#"script scenario;
            events {{ entry main; auxiliary text; }}
            task main() {{
                if_false (memory::i32[0x80]) goto alternate;
                memory::i32[0x108] = native::load_portrait(s32(0xd0000));
                goto joined;
                alternate: memory::i32[0x108] = native::load_portrait(s32({other}));
                joined: if_false (memory::i32[0x84]) goto joined;
                call render;
                end;
            }}
            task render() {{ {action} {draw} return; }}
            text: messages32 {{ line = j"X\0"; }}"#
        );
        assert_eq!(
            resource(&assemble("helper", &source)),
            (other == 0xd0000 && !overwrite).then_some(0xd0000)
        );
    }
}
