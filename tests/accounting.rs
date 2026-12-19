use serde_json::{Value, json};
use toktock::{
    collectors::{Cursor, parse},
    domain::{Event, Issues, Kind, Provider, Quality, Tokens},
};

const CODEX: Provider = Provider::Codex;
const CLAUDE: Provider = Provider::ClaudeCode;
const RECORDS: &str = include_str!("fixtures/codex/records.jsonl");
const ASSISTANTS: &str = include_str!("fixtures/claude_code/assistant.jsonl");

#[derive(Default)]
struct Log {
    cursor: Cursor,
    issues: Issues,
}

impl Log {
    fn push(&mut self, provider: Provider, value: Value) -> Option<Event> {
        let bytes = format!("{value}\r\n");
        parse(
            provider,
            bytes.as_bytes(),
            &mut self.cursor,
            &mut self.issues,
        )
    }

    fn lines(&mut self, provider: Provider, text: &str) -> Vec<Event> {
        text.split_inclusive('\n')
            .filter_map(|line| {
                parse(
                    provider,
                    line.as_bytes(),
                    &mut self.cursor,
                    &mut self.issues,
                )
            })
            .collect()
    }

    fn old(&mut self, info: Value) -> Option<Event> {
        self.push(
            CODEX,
            json!({"type":"event_msg", "timestamp":"2026-05-01T00:00:00Z",
            "payload":{"type":"token_count","info":info}}),
        )
    }
}

fn tokens(input: i64, output: i64) -> Value {
    json!({"input_tokens":input,"output_tokens":output,"total_tokens":input+output,
           "cached_input_tokens":0,"reasoning_output_tokens":0})
}

fn record(id: &str) -> Value {
    json!({"type":"token_usage_record","timestamp":"2026-05-01T00:00:01Z","payload":{
        "thread_id":"alpha","response_id":id,"model":"gpt-test","usage":tokens(10,3)}})
}

#[test]
fn codex_counts_usage_once_and_keeps_cache_and_reasoning_inside_the_total() {
    let mut log = Log::default();
    let rows = log.lines(CODEX, RECORDS);
    assert_eq!(rows.len(), 2);
    let first = &rows[0];
    assert_eq!(first.kind, Kind::Record);
    assert_eq!(first.model, "gpt-test");
    assert_eq!(first.agent, "root");
    assert_eq!(
        first.tokens,
        Tokens {
            input_uncached: 0,
            cache_read: 40,
            cache_write: 60,
            output: 10,
            reasoning: 5,
        }
    );
    assert_eq!(first.tokens.total(), 110);
    assert_eq!(first.original_total, Some(110));
    assert_eq!(first.endpoint, Some(110));
    assert!(first.finalized);
    assert_eq!(first.quality, Quality::Confirmed);
    assert_eq!(rows[1].model, "unknown");
    assert_eq!(rows[1].tokens.total(), 13);
    assert_eq!(rows[1].endpoint, Some(123));
    assert_ne!(first.event_key, rows[1].event_key);
    assert_eq!(log.issues, Issues::default());
}

#[test]
fn claude_usage_is_additive_and_corrections_keep_the_same_identity() {
    let mut log = Log::default();
    let rows = log.lines(CLAUDE, ASSISTANTS);
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0].kind, Kind::Assistant);
    assert_eq!(rows[0].agent, "root");
    assert_eq!(
        rows[0].tokens,
        Tokens {
            input_uncached: 100,
            cache_read: 2000,
            cache_write: 500,
            output: 50,
            reasoning: 0,
        }
    );
    assert_eq!(rows[0].tokens.total(), 2650);
    assert_eq!(rows[0].original_total, None);
    assert_eq!(rows[0].time_ms, Some(1777593660000));
    assert!(!rows[0].finalized);
    assert!(rows[1].finalized);
    assert_eq!(rows[1].tokens.total(), 2604);
    assert_eq!(rows[0].event_key, rows[1].event_key);
    assert_eq!(log.issues, Issues::default());
}

#[test]
fn response_keys_survive_inherited_history_and_session_keys_distinguish_threads() {
    let mut log = Log::default();
    let parent = log.push(CODEX, record("same")).unwrap();
    log.push(CODEX, json!({"type":"session_meta","payload":{
        "id":"child","session_id":"alpha","source":{"subagent":{"thread_spawn":{"parent_thread_id":"alpha","depth":1}}}}}));
    let mut copy = record("same");
    copy["payload"]["session_id"] = json!("alpha");
    copy["payload"]["thread_id"] = json!("child");
    let child = log.push(CODEX, copy).unwrap();
    assert_eq!(child.agent, "child");
    assert_eq!(child.parent_key.as_ref(), Some(&parent.session_key));
    assert_ne!(child.session_key, parent.session_key);
    assert_eq!(child.event_key, parent.event_key);

    let mut assistant = json!({"type":"assistant","sessionId":"bravo","message":{
        "id":"same","usage":{"input_tokens":1,"output_tokens":2}}});
    let first = log.push(CLAUDE, assistant.clone()).unwrap();
    assert_eq!(first.agent, "unknown");
    assert_ne!(first.event_key, parent.event_key);
    assistant["sessionId"] = json!("bravo-copy");
    assistant["isSidechain"] = json!(true);
    assistant["parentUuid"] = json!("message-parent");
    let copy = log.push(CLAUDE, assistant).unwrap();
    assert_eq!(copy.agent, "child");
    assert!(copy.parent_key.is_none());
    assert_eq!(first.event_key, copy.event_key);
}

#[test]
fn request_fallback_is_partial_and_ignores_per_block_uuids() {
    let mut log = Log::default();
    let mut row = json!({"type":"assistant","requestId":"req1","uuid":"u1",
        "timestamp":"2026-05-01T00:00:01Z","sessionId":"bravo","message":{
        "model":"claude-test","usage":{"input_tokens":2,"output_tokens":9}}});
    let first = log.push(CLAUDE, row.clone()).unwrap();
    row["uuid"] = json!("u2");
    row["message"]["usage"]["output_tokens"] = json!(4);
    let last = log.push(CLAUDE, row).unwrap();
    assert_eq!(first.event_key, last.event_key);
    assert_eq!(last.tokens.total(), 6);
    assert_eq!(last.quality, Quality::Partial);
}

#[test]
fn missing_fields_are_not_inferred_from_previous_responses_or_file_time() {
    let mut log = Log::default();
    let mut row = record("r1");
    row["timestamp"] = json!("2026-01-01 12:34:56");
    row["payload"]["model"] = json!("invalid/name");
    let event = log.push(CODEX, row).unwrap();
    assert_eq!(event.time_ms, None);
    assert_eq!(event.model, "unknown");
    assert!(matches!(event.quality, Quality::Unknown | Quality::Partial));
    let row = json!({"type":"assistant","message":{"usage":{"output_tokens":3}}});
    let event = log.push(CLAUDE, row).unwrap();
    assert_eq!(event.time_ms, None);
    assert_eq!(event.model, "unknown");
    assert_eq!(event.quality, Quality::Partial);
    assert_eq!(event.tokens.total(), 3);
}

#[test]
fn cursor_and_events_never_contain_content_raw_ids_paths_or_invalid_models() {
    let mut log = Log::default();
    log.push(
        CODEX,
        json!({"type":"session_meta","payload":{"id":"private-alpha","cwd":"private-root",
        "parent_thread_id":"private-parent","base_instructions":{"text":"private-text"}}}),
    );
    log.push(
        CODEX,
        json!({"type":"turn_context","payload":{
        "turn_id":"private-turn","model":"sk-private-value","cwd":"private-project"}}),
    );
    let row = log.old(json!({"last_token_usage":tokens(10,2)})).unwrap();
    let serialized = serde_json::to_string(&(&log.cursor, &row)).unwrap();
    assert!(!serialized.contains("private"));
    assert!(row.parent_key.is_some() && row.project_key.is_some());
    assert_eq!(row.model, "unknown");
    let row = log.push(CLAUDE, json!({"type":"assistant","sessionId":"private-session",
        "cwd":"private-project","agentId":"private-agent","requestId":"private-request",
        "message":{"model":"private/model","id":"private-message",
        "content":[{"type":"text","text":"private-content"}],"usage":{"input_tokens":7,"output_tokens":2}}})).unwrap();
    let serialized = serde_json::to_string(&(&log.cursor, &row)).unwrap();
    assert!(!serialized.contains("private"));
    assert_eq!(row.model, "unknown");
    assert!(row.project_key.is_some());
}

#[test]
fn bad_lines_are_counted_and_never_poison_later_usage() {
    let mut log = Log::default();
    let rows = log.lines(CODEX, "{\n{\"type\":\"new_format\"}\n{\"type\":\"event_msg\",\"payload\":{\"type\":\"token_count\",\"info\":null}}\n");
    assert!(rows.is_empty());
    assert_eq!(log.issues.invalid_json, 1);
    assert_eq!(log.issues.unsupported, 1);
    assert_eq!(log.issues.missing_usage, 1);
    let unrelated =
        json!({"type":"user","message":{"usage":{"input_tokens":99,"output_tokens":100}}});
    assert!(log.push(CLAUDE, unrelated).is_none());
    assert_eq!(log.push(CODEX, record("valid")).unwrap().tokens.total(), 13);
}

#[test]
fn invalid_counts_are_rejected_even_when_nested_in_a_valid_line() {
    let mut log = Log::default();
    for bad in [
        json!(-1),
        json!(1.5),
        json!("2"),
        json!(u64::MAX),
        json!(i64::MAX),
        json!(true),
    ] {
        let mut row = record("bad");
        row["payload"]["usage"]["input_tokens"] = bad;
        assert!(log.push(CODEX, row).is_none());
    }
    let mut row = record("bad");
    row["payload"]["usage"]["cached_input_tokens"] = json!(11);
    assert!(log.push(CODEX, row).is_none());
    let mut row = record("bad");
    row["payload"]["usage"]["reasoning_output_tokens"] = json!(9);
    assert!(log.push(CODEX, row).is_none());
    assert!(
        log.push(
            CLAUDE,
            json!({"type":"assistant","message":{"usage":{
        "input_tokens":42,"output_tokens":3,"cache_creation_input_tokens":-5}}})
        )
        .is_none()
    );
    assert_eq!(log.issues.invalid_usage, 9);
}

#[test]
fn mismatched_reported_total_does_not_override_the_categories() {
    let mut row = record("odd");
    row["payload"]["usage"]["total_tokens"] = json!(99);
    let mut log = Log::default();
    let event = log.push(CODEX, row).unwrap();
    assert_eq!(event.original_total, Some(99));
    assert_eq!(event.tokens.total(), 13);
    assert_eq!(event.quality, Quality::Partial);
    assert_eq!(log.issues.invalid_usage, 1);
}

fn fresh() -> Log {
    let mut log = Log::default();
    log.push(
        CODEX,
        json!({"type":"session_meta","payload":{"id":"alpha","source":"cli"}}),
    );
    log.push(
        CODEX,
        json!({"type":"turn_context","payload":{"turn_id":"t1","model":"gpt-old"}}),
    );
    log
}

#[test]
fn record_without_a_model_uses_only_the_same_thread_and_explicit_turn() {
    let mut log = fresh();
    let mut item = record("one");
    item["payload"].as_object_mut().unwrap().remove("model");
    item["payload"]["turn_id"] = json!("t1");
    let linked = log.push(CODEX, item.clone()).unwrap();
    assert_eq!(linked.model, "gpt-old");
    assert!(linked.model_from_turn);
    assert_eq!(linked.quality, Quality::Derived);
    for (field, value) in [
        ("turn_id", json!("t2")),
        ("turn_id", Value::Null),
        ("thread_id", json!("child")),
        ("thread_id", Value::Null),
        ("model", json!("bad/model")),
    ] {
        let mut other = item.clone();
        other["payload"][field] = value;
        let event = log.push(CODEX, other).unwrap();
        assert_eq!(event.model, "unknown", "{field}");
        assert!(!event.model_from_turn);
        assert_eq!(event.quality, Quality::Partial);
    }
    let mut explicit = item.clone();
    explicit["payload"]["model"] = json!("gpt-response");
    let direct = log.push(CODEX, explicit).unwrap();
    assert_eq!(direct.model, "gpt-response");
    assert!(!direct.model_from_turn);
    assert_eq!(direct.quality, Quality::Confirmed);
    log.push(
        CODEX,
        json!({"type":"event_msg","payload":{"type":"task_complete"}}),
    );
    assert_eq!(log.push(CODEX, item).unwrap().model, "unknown");
}

#[test]
fn claude_request_metadata_and_cumulative_costs_are_not_assistant_responses() {
    let mut log = Log::default();
    for kind in [
        "api-request-route",
        "api-request-blob",
        "api-request-shape",
        "api-request",
        "atis-latch",
        "cost-state",
    ] {
        assert!(
            log.push(
                CLAUDE,
                json!({"type":kind,"modelUsage":{"total_tokens":500},
            "message":{"id":"not-an-assistant","usage":{"output_tokens":3}}})
            )
            .is_none()
        );
    }
    assert_eq!(log.issues, Issues::default());
    assert!(
        log.push(CLAUDE, json!({"type":"new-unknown-format"}))
            .is_none()
    );
    assert_eq!(log.issues.unsupported, 1);
}

#[test]
fn legacy_counters_resume_across_restarts_and_ignore_repeated_totals() {
    let mut log = fresh();
    let first = log
        .old(json!({"total_token_usage":tokens(100,20)}))
        .unwrap();
    assert_eq!(first.kind, Kind::Snapshot);
    assert_eq!(first.model, "gpt-old");
    assert_eq!(first.tokens.total(), 120);
    assert_eq!(first.quality, Quality::Derived);
    assert_eq!(first.epoch, 0);
    log.cursor = serde_json::from_slice(&serde_json::to_vec(&log.cursor).unwrap()).unwrap();
    assert!(
        log.old(json!({"total_token_usage":tokens(100,20),"last_token_usage":tokens(100,20)}))
            .is_none()
    );
    let second = log
        .old(json!({"total_token_usage":tokens(160,40)}))
        .unwrap();
    assert_eq!(second.tokens.input_uncached, 60);
    assert_eq!(second.tokens.output, 20);
    assert_eq!(second.tokens.total(), 80);
    assert_eq!(second.endpoint, Some(200));
    assert_eq!(second.original_total, Some(80));
    assert_ne!(first.event_key, second.event_key);
    assert_eq!(log.issues.replayed, 1);
}

#[test]
fn opening_carry_forward_and_later_gap_only_credit_the_last_response() {
    let mut log = fresh();
    let first = log
        .old(json!({"total_token_usage":tokens(300,50),"last_token_usage":tokens(30,5)}))
        .unwrap();
    assert_eq!(first.tokens.total(), 35);
    assert_eq!(first.endpoint, Some(350));
    assert_eq!(first.quality, Quality::Partial);
    assert_eq!(log.issues.excluded_tokens, 315);
    let second = log
        .old(json!({"total_token_usage":tokens(400,80),"last_token_usage":tokens(40,10)}))
        .unwrap();
    assert_eq!(second.tokens.total(), 50);
    assert_eq!(second.endpoint, Some(480));
    assert_eq!(log.issues.gaps, 2);
    assert_eq!(log.issues.excluded_tokens, 395);
}

#[test]
fn recomputed_context_is_not_usage_or_a_reset() {
    let mut log = fresh();
    let before = log
        .old(json!({"total_token_usage":tokens(30,7),"last_token_usage":tokens(30,7)}))
        .unwrap();
    let estimate = json!({"input_tokens":0,"output_tokens":0,"total_tokens":4200});
    assert!(
        log.old(json!({"total_token_usage":tokens(30,7),"last_token_usage":estimate}))
            .is_none()
    );
    assert!(
        log.old(json!({"total_token_usage":estimate,"last_token_usage":estimate}))
            .is_none()
    );
    assert!(
        log.old(json!({"last_token_usage":{"total_tokens":4200}}))
            .is_none()
    );
    let after = log.old(json!({"total_token_usage":tokens(32,9)})).unwrap();
    assert_eq!(after.tokens.total(), 4);
    assert_eq!(before.epoch, after.epoch);
    assert_eq!(log.issues.resets, 0);
}

#[test]
fn reset_requires_evidence_and_restarts_an_epoch() {
    let mut log = fresh();
    let original = log
        .old(json!({"total_token_usage":tokens(10,2),"last_token_usage":tokens(10,2)}))
        .unwrap();
    log.old(json!({"total_token_usage":tokens(20,8),"last_token_usage":tokens(10,6)}))
        .unwrap();
    assert!(log.old(json!({"total_token_usage":tokens(9,1)})).is_none());
    assert_eq!(log.issues.resets, 0);
    let reset = log
        .old(json!({"total_token_usage":tokens(10,2),"last_token_usage":tokens(10,2)}))
        .unwrap();
    assert_eq!(reset.tokens.total(), 12);
    assert_eq!(reset.epoch, 1);
    assert_eq!(log.issues.resets, 1);
    assert_ne!(original.event_key, reset.event_key);
}

#[test]
fn legacy_increment_and_mixed_formats_reach_the_store_with_stable_keys() {
    let mut log = fresh();
    let old = log.old(json!({"last_token_usage":tokens(10,3)})).unwrap();
    let retry = fresh()
        .old(json!({"last_token_usage":tokens(10,3)}))
        .unwrap();
    assert_eq!(old.kind, Kind::Increment);
    assert_eq!(old.endpoint, None);
    assert_eq!(old.quality, Quality::Partial);
    assert_eq!(retry.event_key, old.event_key);

    let mut log = fresh();
    let mut modern = record("same");
    modern["payload"]["thread_token_usage"] = tokens(10, 3);
    let record = log.push(CODEX, modern).unwrap();
    let old = log
        .old(json!({"last_token_usage":tokens(10,3),"total_token_usage":tokens(10,3)}))
        .unwrap();
    assert_eq!(record.session_key, old.session_key);
    assert_eq!(record.endpoint, old.endpoint);
    assert_eq!(record.tokens, old.tokens);
    assert_ne!(record.event_key, old.event_key);
}

#[test]
fn old_turn_context_cannot_leak_into_a_new_turn() {
    let mut log = fresh();
    log.push(
        CODEX,
        json!({"type":"event_msg","payload":{"type":"task_complete"}}),
    );
    let after = log.old(json!({"last_token_usage":tokens(3,5)})).unwrap();
    assert_eq!(after.model, "unknown");
}

#[test]
fn a_later_omission_of_cache_or_output_marks_a_partial_revision() {
    let mut log = Log::default();
    let mut row: Value = serde_json::from_str(ASSISTANTS.lines().nth(1).unwrap()).unwrap();
    let original = log.push(CLAUDE, row.clone()).unwrap();
    assert_eq!(original.quality, Quality::Derived);
    for field in [
        "cache_read_input_tokens",
        "cache_creation_input_tokens",
        "output_tokens",
    ] {
        row["message"]["usage"][field] = Value::Null;
        let later = log.push(CLAUDE, row.clone()).unwrap();
        assert_eq!(later.quality, Quality::Partial);
        assert_eq!(original.event_key, later.event_key);
    }
}

#[test]
fn an_explicit_zero_reset_starts_a_new_epoch_without_zero_token_rows() {
    let mut log = fresh();
    log.old(json!({"total_token_usage":tokens(100,20)}))
        .unwrap();
    for _ in 0..2 {
        assert!(
            log.old(json!({"total_token_usage":tokens(0,0),"last_token_usage":tokens(0,0)}))
                .is_none()
        );
    }
    let next = log.old(json!({"total_token_usage":tokens(3,1)})).unwrap();
    assert_eq!(next.epoch, 1);
    assert_eq!(next.tokens.total(), 4);
    assert_eq!(log.issues.resets, 1);
}

#[test]
fn a_missing_cumulative_field_does_not_count_twice_when_the_counter_reappears() {
    let mut log = fresh();
    log.old(json!({"total_token_usage":tokens(10,2)})).unwrap();
    let inc = log.old(json!({"last_token_usage":tokens(5,1)})).unwrap();
    assert_eq!(inc.kind, Kind::Increment);
    log.cursor = serde_json::from_slice(&serde_json::to_vec(&log.cursor).unwrap()).unwrap();
    assert!(log.old(json!({"last_token_usage":tokens(5,1)})).is_none());
    assert!(
        log.old(json!({"total_token_usage":tokens(15,3),"last_token_usage":tokens(5,1)}))
            .is_none()
    );
    let following = log.old(json!({"total_token_usage":tokens(19,5)})).unwrap();
    assert_eq!(following.tokens.total(), 6);
}

#[test]
fn malformed_utf8_and_missing_metadata_do_not_hide_other_lines() {
    let mut log = Log::default();
    assert!(parse(CODEX, b"\xff\n", &mut log.cursor, &mut log.issues).is_none());
    assert_eq!(log.issues.invalid_json, 1);
    let modern = log.push(CODEX, record("r")).unwrap();
    let legacy = log.old(json!({"total_token_usage":tokens(10,3)})).unwrap();
    assert_eq!(modern.session_key, legacy.session_key);
    assert_eq!(legacy.quality, Quality::Partial);
}

#[test]
fn context_estimates_never_create_billable_usage_on_the_first_observation() {
    let mut log = fresh();
    assert!(
        log.old(json!({"total_token_usage":tokens(70,14),
        "last_token_usage":{"input_tokens":0,"output_tokens":0,"total_tokens":4000}}))
            .is_none()
    );
    let after = log.old(json!({"total_token_usage":tokens(73,15)})).unwrap();
    assert_eq!(after.tokens.total(), 4);
}

#[test]
fn a_counter_cannot_be_located_by_one_component_or_by_total_tokens_alone() {
    let mut log = fresh();
    let mut modern = record("r");
    modern["payload"]["thread_token_usage"] = json!({"input_tokens":50, "total_tokens":75});
    let row = log.push(CODEX, modern).unwrap();
    assert_eq!(row.endpoint, None);
    assert_eq!(row.tokens.total(), 13);
    assert_eq!(row.quality, Quality::Partial);
    assert!(
        log.old(json!({"total_token_usage":{"output_tokens":9}}))
            .is_none()
    );
    assert!(
        log.old(json!({"total_token_usage":{"total_tokens":9}}))
            .is_none()
    );
}

#[test]
fn missing_session_id_cannot_merge_unrelated_equal_endpoints() {
    let mut a = Log::default();
    let mut b = Log::default();
    let first = a.old(json!({"total_token_usage":tokens(8,2)})).unwrap();
    let second = b.old(json!({"total_token_usage":tokens(5,5)})).unwrap();
    assert_eq!(first.quality, Quality::Partial);
    assert_ne!(first.event_key, second.event_key);
}

#[test]
fn a_missing_cumulative_breakdown_does_not_discard_known_increments() {
    let mut log = fresh();
    let mut first = tokens(90, 8);
    first["cached_input_tokens"] = json!(62);
    log.old(json!({"total_token_usage":first})).unwrap();
    let second = log
        .old(json!({"total_token_usage":{
        "input_tokens":95,"output_tokens":9,"total_tokens":104}}))
        .unwrap();
    assert_eq!(second.tokens.total(), 6);
    assert_eq!(second.tokens.cache_read, 0);
    assert_eq!(second.quality, Quality::Partial);
    let mut last = tokens(7, 3);
    last["cached_input_tokens"] = json!(5);
    let mut third = tokens(102, 12);
    third["cached_input_tokens"] = json!(69);
    let row = log
        .old(json!({"total_token_usage":third,"last_token_usage":last}))
        .unwrap();
    assert_eq!(row.tokens.total(), 10);
    assert_eq!(row.tokens.input_uncached, 2);
    assert_eq!(row.tokens.cache_read, 5);
}

#[test]
fn a_malformed_modern_usage_cannot_set_the_thread_for_a_later_valid_snapshot() {
    let mut log = Log::default();
    let mut invalid = record("invalid");
    invalid["payload"]["thread_id"] = json!("unrelated");
    invalid["payload"]["usage"]["input_tokens"] = json!(-1);
    assert!(log.push(CODEX, invalid).is_none());
    let modern = log.push(CODEX, record("good")).unwrap();
    let old = log.old(json!({"total_token_usage":tokens(10,3)})).unwrap();
    assert_eq!(old.session_key, modern.session_key);
}

#[test]
fn metadata_and_content_rollout_records_are_neither_usage_nor_format_errors() {
    let mut log = fresh();
    for kind in [
        "dynamic_tools_updated",
        "response_item",
        "inter_agent_communication",
        "inter_agent_communication_metadata",
        "retained_context",
        "realtime_item",
    ] {
        assert!(
            log.push(
                CODEX,
                json!({"type":kind,"payload":{"usage":tokens(77,55)}})
            )
            .is_none()
        );
    }
    assert_eq!(log.issues, Issues::default());
}

#[test]
fn codex_recovery_sequence_conserves_each_token_category_across_checkpoints() {
    let mut log = fresh();
    let mut total = 0;
    for i in 1..=100 {
        let usage = json!({"input_tokens":11*i,"output_tokens":5*i,"total_tokens":16*i,
            "cached_input_tokens":3*i,"cache_write_input_tokens":2*i,"reasoning_output_tokens":4*i});
        let row = log.old(json!({"total_token_usage":usage})).unwrap();
        assert_eq!(
            row.tokens,
            Tokens {
                input_uncached: 6,
                cache_read: 3,
                cache_write: 2,
                output: 5,
                reasoning: 4
            }
        );
        assert_eq!(row.endpoint, Some(16 * i));
        total += row.tokens.total();
        log.cursor = serde_json::from_slice(&serde_json::to_vec(&log.cursor).unwrap()).unwrap();
        assert!(log.old(json!({"total_token_usage":usage})).is_none());
    }
    assert_eq!(total, 1600);
    assert_eq!(log.issues.replayed, 100);
}

#[test]
fn estimates_and_bad_fields_do_not_replace_valid_counter_history() {
    let mut log = fresh();
    let mut first = tokens(100, 7);
    first["cached_input_tokens"] = json!(60);
    log.old(json!({"total_token_usage":first})).unwrap();
    assert!(
        log.old(
            json!({"total_token_usage":{"input_tokens":100,"output_tokens":7},
        "last_token_usage":{"input_tokens":0,"output_tokens":0,"total_tokens":4000}})
        )
        .is_none()
    );
    for field in [
        "input_tokens",
        "output_tokens",
        "cached_input_tokens",
        "cache_write_input_tokens",
        "reasoning_output_tokens",
        "total_tokens",
    ] {
        let mut bad = tokens(103, 10);
        bad[field] = json!(-1);
        assert!(log.old(json!({"total_token_usage":bad})).is_none());
    }
    let mut good = tokens(108, 14);
    good["cached_input_tokens"] = json!(66);
    let row = log.old(json!({"total_token_usage":good})).unwrap();
    assert_eq!(row.tokens.total(), 15);
    assert_eq!(row.tokens.cache_read, 6);
    assert_eq!(row.tokens.input_uncached, 2);
    assert_eq!(row.tokens.output, 7);
    assert_eq!(log.issues.invalid_usage, 6);
    assert_eq!(log.issues.resets, 0);
}

#[test]
fn array_positions_cannot_impersonate_usage_object_fields() {
    let mut row = record("bad");
    row["payload"]["usage"] = json!([10, 3, 13, 0, 0, 0, 0, 0]);
    let mut log = Log::default();
    assert!(log.push(CODEX, row).is_none());
    assert_eq!(log.issues.invalid_usage, 1);
}
