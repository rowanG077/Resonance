use crate::*;

const BATTLE_REQUEST: &str = "result = native::start_battle_simple(4, 13, 1);";
const CAPTURE_STORY: &str = "result = (memory::i32[0x0810] = globals[story::GlobalId::Story]);";
const CHECK_STORY: &str = "memory::i32[0x0810] == 1304000";
const CHECK_BATTLE: &str = "memory::i32[0x0024] == 2";

#[test]
fn calculator_result_survives_a_jump_and_preserves_expression_order() {
    let bytes = compile_body(
        "result = native::random_mod(8);
        goto check;
        check:
        if (result) {
            native::discard_value(result);
            result = (memory::i32[0x0810] = (-(3) - (-2 - 1)));
            result = (memory::i32[0x0810])++;
        }",
    );
    let result = assert_rendering(
        &bytes,
        Context::Unspecified,
        &[
            "result = native::random_mod(divisor: 8);",
            "if (result) {",
            "native::discard_value(value: result);",
            "memory::i32[0x0810] = -(3) - (-2 - 1);",
            "memory::i32[0x0810]++;",
        ],
        &["eval ", "result = memory::"],
    );
    assert_eq!(result.intrinsic_instructions, 0);
    assert_ne!(
        compile_body("native::random_mod(8);"),
        compile_body("result = native::random_mod(8);")
    );
}

#[test]
fn original_loop_and_shared_exit_jumps_survive_structured_source() {
    let bytes = compile_body(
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
    );
    assert_rendering(
        &bytes,
        Context::Unspecified,
        &["loop while (", "block {", "break;", "} else {", "};"],
        &["goto ", "unused_", "if_false", "else {}"],
    );
    assert_ne!(
        compile_body("if (1) { return; };"),
        compile_body("if (1) { return; }")
    );
    // Asgard has a retained jump directly to the instruction between a
    // calculation and its loop test. The jump still needs a relocatable label.
    let reentry = compile_body(
        "start: result = 1;
        recheck: goto check;
        exit: goto done;
        check: if_false (result) goto exit;
        goto start;
        goto recheck;
        goto start;
        done: native::discard_value(2);",
    );
    assert_rendering(
        &reentry,
        Context::Unspecified,
        &["L_0002:", "goto L_0002;"],
        &[],
    );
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
    assert_rendering(
        &bytes,
        Context::Unspecified,
        &[
            "for (memory::i32[0x0808] = 4; memory::i32[0x0808] > 0; memory::i32[0x0808]--) {",
            "switch {",
            "case (memory::i32[0x0808] == 4) {",
            "case (memory::i32[0x0808] >= 1) when (memory::i32[0x0808] <= 2) {",
            "break;",
            "default {",
            "break 2;",
        ],
        &["goto ", "if_false"],
    );
}

fn check_barriers(producer: &str, comparison: &str, origin: &str, barriers: &[&str]) {
    for barrier in barriers {
        let body = format!("{producer} {barrier} result = ({comparison});");
        let text = source(&body).replace("auxiliary:", "task barrier() { return; }\nauxiliary:");
        let bytes = scenario::compile("barrier", &text, definitions()).unwrap();
        let result = assert_rendering(&bytes, Context::Unspecified, &[comparison], &[]);
        assert!(
            result.identities.iter().all(|id| id.native != origin),
            "crossed {barrier}: {}",
            result.source
        );
    }
}

fn external_entry(producer: &str, comparison: &str) -> Decompilation {
    let text = format!(
        "script scenario; use std::story; code_base = 10;
        data {{ word(10); pc(entry); word(0); word(1); dword(1); dword(2000); pc32(event); }}
        task entry() {{ {producer} goto event; }}
        task event() {{ result = ({comparison}); end; }}"
    );
    let bytes = scenario::compile("external-entry", &text, definitions()).unwrap();
    assert_rendering(&bytes, Context::Unspecified, &[], &[])
}

#[test]
fn every_battle_entry_api_establishes_the_same_result_origin() {
    for request in [
        "result = native::start_enemy_battle(200, 1);",
        BATTLE_REQUEST,
        "result = native::start_battle(4, 13, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0);",
    ] {
        check_body(
            &format!("{request} result = (memory::i32[0x0024] == 3);"),
            Context::Unspecified,
            &["battle::BattleOutcome::Defeat"],
            &[],
        );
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
    let result = check_body(
        &body,
        Context::Unspecified,
        &[
            "memory::i32[0x0024] == u16(battle::BattleOutcome::Defeat)",
            "memory::i32[0x0810] == s32(battle::BattleOutcome::Victory)",
            "memory::i32[0x0024] = 2",
            "memory::i32[0x0024] == 3",
            "memory::i32[0x0020] == 2",
            "memory::i16[0x0810] == 2",
            "result = 3;",
        ],
        &[],
    );
    assert_eq!(
        result
            .identities
            .iter()
            .filter(|id| id.native == "memory::battle_outcome")
            .count(),
        2
    );

    check_body(
        "result = (native::start_battle_simple(4, 13, 1) == 2);",
        Context::Unspecified,
        &["battle::BattleOutcome::Victory"],
        &[],
    );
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
    let bytes = compile_body("result = (memory::i32[0x0024] == 3);");
    assert!(
        !scenario::decompile(&bytes, definitions())
            .unwrap()
            .source
            .contains("BattleOutcome::")
    );
}

#[test]
fn battle_result_joins_loops_and_external_entries_require_every_path_to_agree() {
    for (body, named) in [
        (
            format!("if (memory::i32[0x0900]) {{ {BATTLE_REQUEST} }} else {{ {BATTLE_REQUEST} }}"),
            true,
        ),
        (
            format!(
                "if (memory::i32[0x0900]) {{ {BATTLE_REQUEST} }} else {{ result = (memory::i32[0x0024] = 2); }}"
            ),
            false,
        ),
        (
            format!("while (memory::i32[0x0900]) {{ {BATTLE_REQUEST} }}"),
            false,
        ),
        (
            format!(
                "{BATTLE_REQUEST} while (memory::i32[0x0900]) {{ result = --(memory::i32[0x0900]); }}"
            ),
            true,
        ),
        (
            format!(
                "{BATTLE_REQUEST} while (memory::i32[0x0900]) {{ result = (memory::i32[0x0024] = 0); }}"
            ),
            false,
        ),
    ] {
        let result = check_body(
            &format!("{body} result = ({CHECK_BATTLE});"),
            Context::Unspecified,
            &[],
            &[],
        );
        assert_eq!(
            result.source.contains("battle::BattleOutcome::Victory"),
            named,
            "{}",
            result.source
        );
    }
    let result = external_entry(BATTLE_REQUEST, CHECK_BATTLE);
    assert!(!result.source.contains("battle::BattleOutcome::Victory"));
}

#[test]
fn global_snapshots_require_agreeing_paths_and_a_stable_loop_fixed_point() {
    check_body(
        "if (memory::i32[0x0900]) {
            result = (memory::i32[0x0810] = globals[story::GlobalId::Story]);
        } else {
            result = (memory::i32[0x0810] = globals[story::GlobalId::Story]);
        }
        while (memory::i32[0x0900]) { result = (memory::i32[0x0900] -= 1); }
        result = (memory::i32[0x0810] == 1304000);",
        Context::Unspecified,
        &["memory::i32[0x0810] == story::StoryStage::FirstAngelNightCampPending"],
        &[],
    );
    for body in [
        "if (memory::i32[0x0900]) { result = (memory::i32[0x0810] = globals[story::GlobalId::Story]); }
         else { result = (memory::i32[0x0810] = globals[story::GlobalId::WaterSealProgress]); }",
        "if (memory::i32[0x0900]) { result = (memory::i32[0x0810] = globals[story::GlobalId::Story]); }",
        "result = (memory::i32[0x0810] = globals[story::GlobalId::Story]);
         while (memory::i32[0x0900]) { result = (memory::i32[0x0810] = 0); }",
    ] {
        let result = check_body(
            &format!("{body} result = ({CHECK_STORY});"),
            Context::Unspecified,
            &[CHECK_STORY],
            &[],
        );
        assert!(
            !result
                .identities
                .iter()
                .any(|id| id.native == "memory::snapshot32"),
            "{}",
            result.source
        );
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
    let result = check_body(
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
        Context::Unspecified,
        &[
            "memory::i32[0x0810] == story::StoryStage::FirstAngelNightCampPending",
            "memory::i32[0x0818] == story::ColetteAngelStage::FourthSealNightComplete",
            "memory::i32[0x0820] == s32(story::WindSealStage::SealReleaseConversationComplete)",
            "memory::i32[0x0824] == story::WaterSealStage::SealReleaseConversationComplete",
        ],
        &[],
    );
    assert_eq!(
        result
            .identities
            .iter()
            .filter(|id| id.native == "memory::snapshot32")
            .count(),
        4
    );
}

#[test]
fn global_snapshots_do_not_leak_into_external_event_entries_or_callees() {
    let result = external_entry(CAPTURE_STORY, CHECK_STORY);
    assert!(
        !result
            .identities
            .iter()
            .any(|id| id.native == "memory::snapshot32")
    );
    let text = source(
        "result = (memory::i32[0x0810] = globals[story::GlobalId::Story]); call barrier;
        result = (memory::i32[0x0810] == 1304000);",
    )
    .replace(
        "auxiliary:",
        "task barrier() { result = (memory::i32[0x0810] == 1304000); return; }\nauxiliary:",
    );
    let bytes = scenario::compile("callee", &text, definitions()).unwrap();
    let result = assert_rendering(&bytes, Context::Unspecified, &[], &[]);
    assert!(
        !result
            .identities
            .iter()
            .any(|id| id.native == "memory::snapshot32")
    );
}

#[test]
fn copied_item_and_flag_literals_gain_names_without_folding_memory_reads() {
    let result = check_body(
        "result = (memory::i32[0x0808] = u16(115));
        result = (memory::i32[0x080c] = memory::i32[0x0808]);
        result = native::get_item_count(memory::i32[0x080c]);
        result = (memory::i32[0x0810] = s16(104));
        native::set_event_bit(memory::i32[0x0810]);",
        Context::Unspecified,
        &[
            "memory::i32[0x0808] = u16(items::ItemId::Kirima)",
            "memory::i32[0x080C] = memory::i32[0x0808]",
            "get_item_count(item_id: memory::i32[0x080C])",
            "memory::i32[0x0810] = s16(story::StoryFlag::ManualMovementLearned)",
            "set_event_bit(bit: memory::i32[0x0810])",
        ],
        &[],
    );
    assert_eq!(
        result
            .identities
            .iter()
            .filter(|id| id.native == "memory::copy" && id.symbolic)
            .count(),
        2
    );
}

#[test]
fn calculated_ids_copied_to_memory_retain_their_calculator_encoding() {
    check_body(
        "result = (memory::i32[0x0808] = (110 + 5));
        result = native::get_item_count(memory::i32[0x0808]);
        result = (memory::i32[0x0810] = -(s16(-104)));
        native::set_event_bit(memory::i32[0x0810]);",
        Context::Unspecified,
        &[
            "encoded(items::ItemId::Kirima, 110 + 5)",
            "encoded(story::StoryFlag::ManualMovementLearned, -s16(-104))",
        ],
        &[],
    );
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
    let bytes = scenario::compile("call-barrier", &text, definitions()).unwrap();
    assert_rendering(&bytes, Context::Unspecified, &[], &["items::ItemId::"]);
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
        let result = check_body(
            &format!(
                "result = (memory::i32[0x0808] = 115); {barrier}
            result = native::get_item_count(memory::i32[0x0808]);"
            ),
            Context::Unspecified,
            &[],
            &["ItemId::Kirima"],
        );
        if barrier.contains("= 116") {
            assert!(result.source.contains("ItemId::Amango"));
        }
    }
}

#[test]
fn one_copied_literal_used_in_different_identity_domains_stays_numeric() {
    check_body("result = (memory::i32[0x0808] = 104);
        result = native::change_item_count(memory::i32[0x0808], native::test_event_bit(memory::i32[0x0808]));",
        Context::Unspecified,
        &[],
        &["StoryFlag::ManualMovementLearned", "items::ItemId::"],
    );
}
