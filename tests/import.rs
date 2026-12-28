use serde_json::json;
use std::{
    fs::{self, OpenOptions},
    io::Write,
    path::Path,
};
use tempfile::{TempDir, tempdir};
use toktock::{
    config::{Config, Home},
    db,
    scan::{scan, status},
};

fn setup() -> (TempDir, Home, Config) {
    let dir = tempdir().unwrap();
    let h = Home::at(dir.path().to_owned()).unwrap();
    let mut cfg = h.init().unwrap();
    cfg.collectors.codex.paths = vec![h.root().join("codex")];
    cfg.collectors.claude_code.paths = vec![h.root().join("claude")];
    for path in [
        &cfg.collectors.codex.paths[0],
        &cfg.collectors.claude_code.paths[0],
    ] {
        fs::create_dir_all(path).unwrap()
    }
    h.save(&cfg, &Config::default()).unwrap();
    (dir, h, cfg)
}

fn get(h: &Home, cfg: &Config) -> (i64, i64) {
    let reader = db::reader(&h.database(cfg).unwrap()).unwrap();
    reader
        .query_row(
            "SELECT count(*),COALESCE(SUM(total),0) FROM usage",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap()
}
fn append(path: &Path, s: &str) {
    OpenOptions::new()
        .append(true)
        .open(path)
        .unwrap()
        .write_all(s.as_bytes())
        .unwrap();
}
fn claude(mid: &str, out: i64, finalized: bool) -> String {
    let stop = finalized.then_some("end_turn");
    json!({"type":"assistant","sessionId":"s-private","requestId":"test-request","timestamp":"2026-02-01T11:00:01Z","message":{"id":mid,"model":"claude-test","content":[{"text":"sentinel-private-content"}],"usage":{"input_tokens":2,"cache_read_input_tokens":3,"cache_creation_input_tokens":5,"output_tokens":out},"stop_reason":stop}}).to_string()+"\n"
}
fn counts(n: i64) -> serde_json::Value {
    json!({"input_tokens":n,"cached_input_tokens":0,"output_tokens":0,"reasoning_output_tokens":0,"total_tokens":n})
}
fn snap(n: i64, last: i64) -> String {
    json!({"type":"event_msg","timestamp":"2026-02-01T11:00:02Z","payload":{"type":"token_count","info":{"total_token_usage":counts(n),"last_token_usage":counts(last)}}}).to_string()+"\n"
}
fn modern(id: &str, n: i64, end: i64) -> String {
    json!({"type":"token_usage_record","timestamp":"2026-02-01T11:00:02Z","payload":{"response_id":id,"thread_id":"s-private","model":"gpt-test","usage":counts(n),"thread_token_usage":counts(end)}}).to_string()+"\n"
}
fn meta() -> String {
    json!({"type":"session_meta","payload":{"id":"s-private","cwd":"sentinel-private-path"}})
        .to_string()
        + "\n"
}

#[test]
fn turn_model_provenance_survives_resume_but_loses_to_response_metadata() {
    use toktock::{aggregate::Filter, report};
    let (_dir, home, cfg) = setup();
    let path = home.root().join("codex/turn.jsonl");
    let copy = home.root().join("codex/copy.jsonl");
    let context = json!({"type":"turn_context","payload":{"turn_id":"first","model":"gpt-turn"}});
    fs::write(&path, format!("{}{context}\n", meta())).unwrap();
    assert_eq!(scan(&home, &cfg, false).unwrap().events, 0);
    let mut record: serde_json::Value = serde_json::from_str(&modern("r", 13, 13)).unwrap();
    record["payload"]["turn_id"] = json!("first");
    record["payload"]["model"] = json!(null);
    let linked = format!("{record}\n");
    append(&path, &linked);
    let check = |model: &str, contextual: i64| {
        let status = scan(&home, &cfg, false).unwrap();
        assert_eq!((status.events, status.total_tokens), (1, 13));
        assert_eq!(status.turn_model_events, contextual as u64);
        assert_eq!(status.unknown_model_events, 0);
        let db = db::reader(&home.database(&cfg).unwrap()).unwrap();
        let now = "2026-02-01T11:01:00Z".parse().unwrap();
        let summary = report::summary(&db, &cfg, now, &Filter::default()).unwrap();
        assert_eq!(summary.week_by_model[0].name, model);
        assert_eq!(summary.today.turn_model_events, contextual);
        assert_eq!(summary.today.derived, contextual);
        assert_eq!(
            report::sessions(&db, None, None, 10).unwrap()[0].totals,
            summary.today
        );
    };
    check("gpt-turn", 1);
    fs::write(&copy, modern("r", 13, 13)).unwrap();
    check("gpt-test", 0);
    fs::remove_file(&copy).unwrap();
    check("gpt-turn", 1);
    append(&path, &modern("r", 13, 13));
    append(&path, &linked);
    check("gpt-test", 0);
    record["timestamp"] = json!("2026-02-01T11:00:03Z");
    append(&path, &format!("{record}\n"));
    check("gpt-turn", 1);
}

#[test]
#[cfg(windows)]
fn windows_separator_styles_share_one_source_and_cursor() {
    let (_d, home, mut cfg) = setup();
    let parent = home.root().join("codex").join("nested");
    fs::create_dir(&parent).unwrap();
    let log = parent.join("response.jsonl");
    fs::write(&log, modern("r1", 13, 13)).unwrap();
    cfg.collectors.codex.paths = vec![parent];
    assert_eq!(scan(&home, &cfg, false).unwrap().total_tokens, 13);
    cfg.collectors.codex.paths = vec![home.root().join("codex/nested")];
    let again = scan(&home, &cfg, false).unwrap();
    assert_eq!(
        (
            again.files,
            again.stats.retained_files,
            again.stats.parsed_bytes
        ),
        (1, 0, 0)
    );
    append(&log, &modern("r2", 5, 18));
    let added = scan(&home, &cfg, false).unwrap();
    assert_eq!((added.total_tokens, added.files), (18, 1));
    assert_eq!(added.stats.parsed_bytes, modern("r2", 5, 18).len() as u64);
}

#[test]
fn changing_roots_keeps_history_visible_and_moves_ownership_of_unchanged_files() {
    let (_d, home, mut cfg) = setup();
    let sub = home.root().join("codex/sub");
    fs::create_dir(&sub).unwrap();
    let log = sub.join("entry.jsonl");
    fs::write(&log, modern("id-1", 17, 17)).unwrap();
    let initial = scan(&home, &cfg, false).unwrap();
    assert_eq!(initial.total_tokens, 17);
    cfg.collectors.codex.enabled = false;
    let disabled = scan(&home, &cfg, false).unwrap();
    assert_eq!(disabled.total_tokens, 17);
    assert_eq!(disabled.stats.retained_files, 1);
    assert!(disabled.warnings() > initial.warnings());
    cfg.collectors.codex.enabled = true;
    cfg.collectors.codex.paths = vec![sub];
    let moved = scan(&home, &cfg, false).unwrap();
    assert_eq!(moved.total_tokens, 17);
    assert_eq!(moved.stats.unchanged_files, 1);
    assert_eq!(moved.stats.retained_files, 0);
    assert_eq!(moved.warnings(), initial.warnings());
    fs::remove_file(log).unwrap();
    let deleted = scan(&home, &cfg, false).unwrap();
    assert_eq!(deleted.stats.removed_files, 1);
    assert_eq!(deleted.events, 0);
}

#[test]
fn no_session_id_means_no_cross_file_counter_match_or_invented_session() {
    let (_dir, home, cfg) = setup();
    let a = home.root().join("codex/a.jsonl");
    let b = home.root().join("codex/b.jsonl");
    let mut record: serde_json::Value = serde_json::from_str(&modern("id-1", 17, 17)).unwrap();
    record["payload"]
        .as_object_mut()
        .unwrap()
        .remove("thread_id");
    fs::write(&a, format!("{record}\n")).unwrap();
    fs::write(&b, snap(17, 17)).unwrap();
    let independent = scan(&home, &cfg, false).unwrap();
    assert_eq!(independent.total_tokens, 34);
    assert_eq!(independent.unknown_session_events, 2);
    let read = db::reader(&home.database(&cfg).unwrap()).unwrap();
    assert!(
        toktock::report::sessions(&read, None, None, 10)
            .unwrap()
            .is_empty()
    );
    drop(read);
    fs::remove_file(&b).unwrap();
    append(&a, &snap(17, 17));
    let same_log = scan(&home, &cfg, false).unwrap();
    assert_eq!(same_log.total_tokens, 17);
    assert_eq!(same_log.duplicate_records, 1);
}

#[test]
fn old_and_new_codex_counters_reconcile_across_files_and_restart() {
    let (_d, h, c) = setup();
    let p = h.root().join("codex/a.jsonl");
    let copy = h.root().join("codex/b.jsonl");
    fs::write(&p, meta() + &snap(10, 10) + &snap(17, 7) + &snap(17, 7)).unwrap();
    scan(&h, &c, false).unwrap();
    assert_eq!(get(&h, &c), (2, 17));
    fs::write(&copy, meta() + &modern("id-1", 7, 17)).unwrap();
    for n in 0..10 {
        let report = scan(&h, &c, false).unwrap();
        assert_eq!(get(&h, &c), (2, 17));
        if n > 0 {
            assert_eq!(report.stats.parsed_bytes, 0)
        }
    }
    fs::remove_file(&copy).unwrap();
    scan(&h, &c, true).unwrap();
    assert_eq!(get(&h, &c), (2, 17));
    append(&p, &modern("id-1", 7, 17));
    scan(&h, &c, false).unwrap();
    assert_eq!(get(&h, &c), (2, 17));
    fs::copy(&p, &copy).unwrap();
    scan(&h, &c, false).unwrap();
    fs::remove_file(&p).unwrap();
    scan(&h, &c, false).unwrap();
    assert_eq!(get(&h, &c), (2, 17));
}

#[test]
fn complete_lines_only_and_lower_final_value_wins() {
    let (_d, h, c) = setup();
    let p = h.root().join("claude/s.jsonl");
    let copy = h.root().join("claude/copy.jsonl");
    fs::write(&p, claude("m", 9, false)).unwrap();
    fs::copy(&p, &copy).unwrap();
    append(&p, "bad-json\n");
    let next = claude("m", 4, true);
    append(&p, &next[..next.len() - 1]);
    let report = scan(&h, &c, false).unwrap();
    assert_eq!(report.pending_files, 1);
    assert_eq!(report.issues.invalid_json, 1);
    assert_eq!(get(&h, &c), (1, 19));
    append(&p, "\n");
    let report = scan(&h, &c, false).unwrap();
    assert_eq!(report.pending_files, 0);
    assert_eq!(report.stats.parsed_bytes, next.len() as u64);
    assert_eq!(get(&h, &c), (1, 14));
    fs::remove_file(p).unwrap();
    scan(&h, &c, false).unwrap();
    assert_eq!(get(&h, &c), (1, 19));
    fs::remove_file(copy).unwrap();
    scan(&h, &c, false).unwrap();
    assert_eq!(get(&h, &c), (0, 0));
}

#[test]
fn rewrite_then_grow_truncate_rotate_and_recreate() {
    let (_d, h, c) = setup();
    let p = h.root().join("claude/s.jsonl");
    fs::write(&p, claude("a", 1, true)).unwrap();
    scan(&h, &c, false).unwrap();
    fs::write(&p, claude("a", 3, true) + &claude("b", 4, true)).unwrap();
    scan(&h, &c, false).unwrap();
    assert_eq!(get(&h, &c), (2, 27));
    fs::write(&p, claude("a", 2, true)).unwrap();
    scan(&h, &c, false).unwrap();
    assert_eq!(get(&h, &c), (1, 12));
    fs::rename(&p, p.with_extension("bak")).unwrap();
    fs::write(&p, claude("c", 6, true)).unwrap();
    scan(&h, &c, false).unwrap();
    assert_eq!(get(&h, &c), (1, 16));
    let path = h.database(&c).unwrap();
    let bytes = fs::read(&path).unwrap();
    for secret in [
        "sentinel-private-content",
        "s-private",
        "s.jsonl",
        h.root().to_str().unwrap(),
    ] {
        assert!(!bytes.windows(secret.len()).any(|s| s == secret.as_bytes()));
    }
    let reader = db::reader(&path).unwrap();
    assert_eq!(status(&reader).unwrap().files, 1);
}

#[test]
fn corrupted_archive_is_reported_and_keeps_previous_data() {
    let (_d, h, c) = setup();
    let p = h.root().join("codex/archive.jsonl.zst");
    fs::write(
        &p,
        zstd::encode_all((meta() + &modern("resp", 3, 3)).as_bytes(), 1).unwrap(),
    )
    .unwrap();
    scan(&h, &c, false).unwrap();
    assert_eq!(get(&h, &c), (1, 3));
    fs::write(&p, b"not zstd").unwrap();
    let report = scan(&h, &c, false).unwrap();
    assert_eq!(report.stats.read_errors, 1);
    assert_eq!(get(&h, &c), (1, 3));
}

#[test]
fn independent_equal_increments_with_distinct_endpoints_and_one_modern_record() {
    let (_d, h, c) = setup();
    let p = h.root().join("codex/records.jsonl");
    fs::write(
        &p,
        meta() + &snap(7, 7) + &snap(14, 7) + &modern("modern-b", 7, 14),
    )
    .unwrap();
    scan(&h, &c, false).unwrap();
    assert_eq!(get(&h, &c), (2, 14));
}

#[test]
fn records_in_copied_and_parallel_agent_histories_have_stable_owners() {
    let (_d, h, c) = setup();
    let p = h.root().join("codex/parent.jsonl");
    let child = h.root().join("codex/child.jsonl");
    let parent = modern("r1", 10, 10);
    let header = json!({"type":"session_meta","payload":{
        "id":"s-private", "source":"cli", "cwd":"sentinel-private-path"
    }})
    .to_string()
        + "\n";
    fs::write(&p, header + &parent).unwrap();
    let start =
        json!({"type":"session_meta","payload":{"id":"child","parent_thread_id":"s-private"}})
            .to_string()
            + "\n";
    fs::write(
        &child,
        start
            + "{\"type\":\"response_item\"}\n"
            + &parent
            + &modern("r2", 10, 10).replace("s-private", "child"),
    )
    .unwrap();
    scan(&h, &c, false).unwrap();
    assert_eq!(get(&h, &c), (2, 20));
    let read = db::reader(&h.database(&c).unwrap()).unwrap();
    assert_eq!(
        read.query_row("SELECT count(DISTINCT session_key) FROM usage", [], |r| r
            .get::<_, i64>(
            0
        ))
        .unwrap(),
        2
    );
    assert_eq!(
        read.query_row(
            "SELECT count(*) FROM usage WHERE project_key IS NOT NULL AND agent='root'",
            [],
            |r| r.get::<_, i64>(0)
        )
        .unwrap(),
        1
    );
    assert_eq!(
        read.query_row(
            "SELECT count(*) FROM usage WHERE parent_key IS NOT NULL AND agent='child'",
            [],
            |r| r.get::<_, i64>(0)
        )
        .unwrap(),
        1
    );
}

#[test]
fn missing_folder_is_not_a_confirmed_deletion_and_rebuild_keeps_old_db() {
    let (_d, h, c) = setup();
    let p = h.root().join("codex/records.jsonl");
    fs::write(&p, meta() + &modern("r", 12, 12)).unwrap();
    scan(&h, &c, false).unwrap();
    let old = h.database(&c).unwrap();
    let alt = h.root().join("offline");
    fs::rename(h.root().join("codex"), &alt).unwrap();
    let s = scan(&h, &c, false).unwrap();
    assert_eq!(s.stats.missing_folders, 1);
    assert_eq!(get(&h, &c), (1, 12));
    assert!(toktock::scan::rebuild(&h, &c).is_err());
    assert_eq!(h.read().unwrap(), c);
    fs::rename(&alt, h.root().join("codex")).unwrap();
    fs::write(&p, meta() + &modern("r", 15, 15)).unwrap();
    toktock::scan::rebuild(&h, &c).unwrap();
    let new = h.read().unwrap();
    assert_ne!(old, h.database(&new).unwrap());
    assert_eq!(get(&h, &new), (1, 15));
    assert_eq!(get(&h, &c), (1, 12));
}

#[test]
fn oversized_record_and_partial_tail_do_not_block_following_records() {
    let (_d, h, c) = setup();
    let p = h.root().join("claude/s.jsonl");
    fs::write(&p, "a".repeat(8 * 1024 * 1024 + 10)).unwrap();
    let s = scan(&h, &c, false).unwrap();
    assert_eq!(s.pending_files, 1);
    append(&p, &format!("\n{}", claude("next", 4, true)));
    let s = scan(&h, &c, false).unwrap();
    assert_eq!(s.issues.oversized, 1);
    assert_eq!(s.pending_files, 0);
    assert_eq!(get(&h, &c), (1, 14));
}

#[test]
fn failed_write_rolls_back_offset_and_all_new_rows() {
    let (_d, h, c) = setup();
    let p = h.root().join("claude/s.jsonl");
    fs::write(&p, claude("one", 1, true)).unwrap();
    scan(&h, &c, false).unwrap();
    let db = db::writer(&h.database(&c).unwrap()).unwrap();
    db.execute_batch(
        "CREATE TRIGGER fail BEFORE UPDATE ON sources BEGIN SELECT RAISE(ABORT,'fault'); END;",
    )
    .unwrap();
    let extra = claude("two", 2, true);
    append(&p, &extra);
    assert!(scan(&h, &c, false).is_err());
    assert_eq!(get(&h, &c), (1, 11));
    db.execute_batch("DROP TRIGGER fail;").unwrap();
    let s = scan(&h, &c, false).unwrap();
    assert_eq!(s.stats.parsed_bytes, extra.len() as u64);
    assert_eq!(get(&h, &c), (2, 23));
}

fn request_only(out: i64, finalized: bool) -> String {
    let mut data: serde_json::Value =
        serde_json::from_str(&claude("unused", out, finalized)).unwrap();
    data["message"].as_object_mut().unwrap().remove("id");
    data.to_string() + "\n"
}

#[test]
fn request_id_connects_claude_revisions_with_and_without_message_id() {
    let (_d, h, c) = setup();
    let p = h.root().join("claude/partial.jsonl");
    let q = h.root().join("claude/final.jsonl");
    fs::write(&p, request_only(230, false)).unwrap();
    scan(&h, &c, false).unwrap();
    assert_eq!(get(&h, &c), (1, 240));
    fs::write(&q, claude("r", 4, true)).unwrap();
    for verify in [false, true, false] {
        scan(&h, &c, verify).unwrap();
        assert_eq!(get(&h, &c), (1, 14));
    }
    fs::remove_file(&q).unwrap();
    scan(&h, &c, false).unwrap();
    assert_eq!(get(&h, &c), (1, 240));
    fs::write(&p, claude("r", 230, false) + &request_only(2, true)).unwrap();
    scan(&h, &c, false).unwrap();
    assert_eq!(get(&h, &c), (1, 12));
    fs::write(&p, claude("r", 230, false)).unwrap();
    scan(&h, &c, false).unwrap();
    assert_eq!(get(&h, &c), (1, 240));
}

#[test]
fn request_id_alone_cannot_replace_two_distinct_message_ids() {
    let (_d, h, c) = setup();
    let p = h.root().join("claude/messages.jsonl");
    fs::write(
        &p,
        claude("r", 20, true) + &claude("r2", 30, true) + &request_only(45, true),
    )
    .unwrap();
    let result = scan(&h, &c, false).unwrap();
    assert_eq!(get(&h, &c), (2, 70));
    assert_eq!(
        (result.ambiguous_records, result.unallocated_tokens),
        (1, 55)
    );
}

fn without_endpoint(id: &str) -> String {
    let mut data: serde_json::Value = serde_json::from_str(&modern(id, 7, 7)).unwrap();
    data["payload"]
        .as_object_mut()
        .unwrap()
        .remove("thread_token_usage");
    data.to_string() + "\n"
}

#[test]
fn missing_endpoints_pair_nearest_times_once_and_keep_outside_records() {
    fn at(line: String, ms: Option<i64>) -> String {
        let mut data: serde_json::Value = serde_json::from_str(&line).unwrap();
        if let Some(ms) = ms {
            let time = jiff::Timestamp::from_millisecond(1_760_000_000_000 + ms).unwrap();
            data["timestamp"] = json!(time);
        } else {
            data.as_object_mut().unwrap().remove("timestamp");
        }
        data.to_string() + "\n"
    }
    for (old, new, expected) in [
        (vec![Some(0), Some(8000)], vec![Some(4000), Some(-4000)], 2),
        (vec![Some(0), Some(8000)], vec![Some(4000), Some(0)], 2),
        (vec![Some(0)], vec![Some(-5000)], 1),
        (vec![Some(0)], vec![Some(5000)], 1),
        (vec![Some(0)], vec![Some(5001)], 2),
        (vec![Some(0), Some(20000)], vec![None, Some(4000)], 2),
        (vec![None], vec![Some(5001)], 1),
        (vec![None], vec![None], 1),
    ] {
        let (_d, h, cfg) = setup();
        let mut log = meta();
        for (i, stamp) in old.iter().enumerate() {
            log += &at(snap(7 * (i as i64 + 1), 7), *stamp);
        }
        for (i, stamp) in new.iter().enumerate() {
            log += &at(without_endpoint(&format!("r{i}")), *stamp);
        }
        fs::write(h.root().join("codex/sample.jsonl"), log).unwrap();
        let s = scan(&h, &cfg, false).unwrap();
        assert_eq!(s.events, expected, "{old:?} {new:?}");
        assert_eq!(s.total_tokens, 7 * expected as i64);
        assert_eq!(
            s.ambiguous_records + s.events,
            (old.len() + new.len()) as u64
        );
    }
}

#[test]
fn each_record_without_an_endpoint_covers_at_most_one_equal_legacy_increment() {
    let (_d, h, c) = setup();
    let p = h.root().join("codex/records.jsonl");
    fs::write(
        &p,
        meta() + &snap(7, 7) + &snap(14, 7) + &without_endpoint("r1"),
    )
    .unwrap();
    scan(&h, &c, false).unwrap();
    assert_eq!(get(&h, &c), (2, 14));
    append(&p, &without_endpoint("r2"));
    scan(&h, &c, false).unwrap();
    assert_eq!(get(&h, &c), (2, 14));
    append(&p, &without_endpoint("r3"));
    scan(&h, &c, false).unwrap();
    assert_eq!(get(&h, &c), (3, 21));
}

#[test]
fn replacement_with_matching_length_and_timestamps_is_not_an_unchanged_log() {
    let (_d, home, cfg) = setup();
    let log = home.root().join("claude/entry.jsonl");
    let other = log.with_extension("tmp");
    fs::write(&log, claude("old", 1, true)).unwrap();
    assert_eq!(scan(&home, &cfg, false).unwrap().total_tokens, 11);
    let original = log.metadata().unwrap();
    let times = fs::FileTimes::new().set_modified(original.modified().unwrap());
    #[cfg(windows)]
    let times = {
        use std::os::windows::fs::FileTimesExt;
        times.set_created(original.created().unwrap())
    };
    fs::write(&other, claude("new", 9, true)).unwrap();
    OpenOptions::new()
        .write(true)
        .open(&other)
        .unwrap()
        .set_times(times)
        .unwrap();
    fs::rename(&other, &log).unwrap();
    let replacement = log.metadata().unwrap();
    assert_eq!(
        original.modified().unwrap(),
        replacement.modified().unwrap()
    );
    assert_eq!(original.len(), replacement.len());
    let changed = scan(&home, &cfg, false).unwrap();
    assert_eq!((changed.stats.updated_files, changed.total_tokens), (1, 19));
    assert_eq!(get(&home, &cfg), (1, 19));
    let same = scan(&home, &cfg, false).unwrap();
    assert_eq!(
        (same.stats.unchanged_files, same.stats.parsed_bytes),
        (1, 0)
    );
}

#[test]
fn same_size_correction_with_restored_mtime_is_detected() {
    let (_d, h, cfg) = setup();
    let log = h.root().join("claude/entry.jsonl");
    fs::write(&log, claude("a", 1, true)).unwrap();
    let modified = log.metadata().unwrap().modified().unwrap();
    assert_eq!(scan(&h, &cfg, false).unwrap().total_tokens, 11);
    // Keep both writes out of the same filesystem timestamp tick on Windows.
    #[cfg(windows)]
    std::thread::sleep(std::time::Duration::from_millis(50));
    fs::write(&log, claude("a", 6, true)).unwrap();
    OpenOptions::new()
        .write(true)
        .open(&log)
        .unwrap()
        .set_modified(modified)
        .unwrap();
    assert_eq!(log.metadata().unwrap().modified().unwrap(), modified);
    let corrected = scan(&h, &cfg, false).unwrap();
    assert_eq!(
        (corrected.stats.updated_files, corrected.total_tokens),
        (1, 16)
    );
    assert_eq!(scan(&h, &cfg, true).unwrap().total_tokens, 16);
}

#[test]
fn replaced_file_can_reuse_only_an_identical_committed_prefix() {
    let (_d, h, c) = setup();
    let path = h.root().join("claude/test.jsonl");
    let copy = h.root().join("claude/replacement.tmp");
    let head = claude("one", 1, true);
    let tail = claude("two", 2, true);
    fs::write(&path, &head).unwrap();
    scan(&h, &c, false).unwrap();
    fs::write(&copy, head.clone() + &tail).unwrap();
    fs::rename(&copy, &path).unwrap();
    let s = scan(&h, &c, false).unwrap();
    assert_eq!(s.stats.parsed_bytes, tail.len() as u64);
    assert_eq!(s.stats.verified_bytes, head.len() as u64);
    assert_eq!(get(&h, &c), (2, 23));

    let other = claude("one", 8, true) + &tail + &claude("third", 3, true);
    fs::write(&copy, &other).unwrap();
    fs::rename(&copy, &path).unwrap();
    let s = scan(&h, &c, false).unwrap();
    assert_eq!(s.stats.parsed_bytes, other.len() as u64);
    assert_eq!(get(&h, &c), (3, 43));
}

#[test]
fn dashboard_groups_known_agents_and_projects_without_exposing_paths() {
    use toktock::{
        aggregate::Group,
        dashboard::{Dashboard, Selection},
    };
    let (_d, h, mut cfg) = setup();
    let start = |id: &str, attrs: serde_json::Value| {
        let mut payload = attrs;
        payload["id"] = json!(id);
        json!({"type":"session_meta","payload":payload}).to_string() + "\n"
    };
    let rows = [
        (
            "root",
            "10",
            10,
            json!({"source":"cli","cwd":"secret-project-A"}),
        ),
        (
            "child",
            "11",
            11,
            json!({"parent_thread_id":"root","cwd":"secret-project-A"}),
        ),
        (
            "other",
            "12",
            12,
            json!({"source":"cli","cwd":"secret-project-B"}),
        ),
        ("mystery", "13", 13, json!({})),
    ];
    for (id, response, n, attrs) in rows {
        fs::write(
            h.root().join(format!("codex/{id}.jsonl")),
            start(id, attrs) + &modern(response, n, n).replace("s-private", id),
        )
        .unwrap();
    }
    scan(&h, &cfg, false).unwrap();
    cfg.ui.share_by = "agent".into();
    cfg.validate().unwrap();
    let mut selection = Selection::new(&cfg);
    let read = db::reader(&h.database(&cfg).unwrap()).unwrap();
    let dashboard =
        |s| Dashboard::read(&read, &cfg, s, "2026-02-01T12:00:00Z".parse().unwrap()).unwrap();
    let agents = dashboard(selection.clone());
    assert_eq!(agents.trend.total, 46);
    assert_eq!(
        agents
            .ranking
            .iter()
            .map(|r| (r.name.as_str(), r.total))
            .collect::<Vec<_>>(),
        [("root", 22), ("unknown", 13), ("child", 11)]
    );
    selection.alternate_group();
    assert_eq!(selection.by, Group::Project);
    let projects = dashboard(selection.clone());
    assert_eq!(
        projects.ranking.iter().map(|r| r.total).collect::<Vec<_>>(),
        [21, 13, 12]
    );
    assert_eq!(projects.ranking[1].name, "unknown");
    assert!(projects.ranking.iter().all(|r| r.name == "unknown"
        || (r.name.len() == 32 && r.name.bytes().all(|b| b.is_ascii_hexdigit()))));
    assert!(
        !serde_json::to_string(&projects.ranking)
            .unwrap()
            .contains("secret-project")
    );
    selection.alternate_group();
    assert_eq!(selection.by, Group::Model);
}

#[test]
fn dashboard_default_today_uses_the_configured_day_start() {
    use toktock::dashboard::{Dashboard, Selection};

    let (_dir, home, mut cfg) = setup();
    cfg.general.timezone = "UTC".parse().unwrap();
    scan(&home, &cfg, false).unwrap();
    let db = db::reader(&home.database(&cfg).unwrap()).unwrap();
    let now = "2026-02-01T02:00:00Z".parse().unwrap();
    let standard = Dashboard::read(&db, &cfg, Selection::new(&cfg), now).unwrap();
    assert_eq!(standard.selection.range.label(), "Today");
    assert_eq!(
        standard.window.start,
        "2026-02-01T00:00:00Z".parse().unwrap()
    );
    assert_eq!(standard.window.end, "2026-02-02T00:00:00Z".parse().unwrap());

    let mut custom = cfg.clone();
    custom.general.day_start = "06:00".parse().unwrap();
    let changed = Dashboard::read(&db, &custom, Selection::new(&custom), now).unwrap();
    assert_eq!(
        changed.window.start,
        "2026-01-31T06:00:00Z".parse().unwrap()
    );
    assert_eq!(changed.window.end, "2026-02-01T06:00:00Z".parse().unwrap());
    assert_ne!(standard.window, changed.window);
}

#[test]
fn dashboard_custom_starts_only_change_local_comparison_cards() {
    use toktock::{
        aggregate::{Filter, Group},
        dashboard::{Dashboard, Selection},
        report,
    };
    let (_dir, home, mut cfg) = setup();
    cfg.ui.range = "7d".into();
    fs::write(
        home.root().join("codex/comparison.jsonl"),
        meta() + &modern("comparison", 10, 10),
    )
    .unwrap();
    scan(&home, &cfg, false).unwrap();
    let db = db::reader(&home.database(&cfg).unwrap()).unwrap();
    let now = "2026-02-01T12:00:00Z".parse().unwrap();
    let standard = Dashboard::read(&db, &cfg, Selection::new(&cfg), now).unwrap();
    let public = report::summary(&db, &cfg, now, &Filter::default()).unwrap();
    assert_eq!(
        (
            standard.summary.today.total,
            standard.summary.week.total,
            standard.summary.month.total,
        ),
        (10, 10, 10)
    );

    let mut custom = cfg.clone();
    custom.general.day_start = "21:00".parse().unwrap();
    custom.general.week_start = "Sun 21:00".parse().unwrap();
    custom.general.month_start = "01 21:00".parse().unwrap();
    let changed = Dashboard::read(&db, &custom, Selection::new(&custom), now).unwrap();
    let public_with_custom = report::summary(&db, &custom, now, &Filter::default()).unwrap();
    assert!(changed.summary.week_by_model.is_empty());
    assert!(changed.summary.week_by_provider.is_empty());
    for report in [&public, &public_with_custom] {
        assert_eq!(report.week_by_model[0].name, "gpt-test");
        assert_eq!(report.week_by_model[0].total, 10);
        assert_eq!(report.week_by_provider[0].name, "codex");
        assert_eq!(report.week_by_provider[0].total, 10);
    }
    assert_eq!(
        (
            changed.summary.today.total,
            changed.summary.week.total,
            changed.summary.month.total,
        ),
        (0, 0, 0)
    );
    assert_eq!(standard.window, changed.window);
    assert_eq!(standard.series, changed.series);
    assert_eq!(
        (public.today, public.week, public.month),
        (
            public_with_custom.today,
            public_with_custom.week,
            public_with_custom.month,
        )
    );

    for by in [Group::Provider, Group::Model, Group::Agent, Group::Project] {
        let mut selection = Selection::new(&cfg);
        selection.by = by;
        let standard = Dashboard::read(&db, &cfg, selection.clone(), now).unwrap();
        let changed = Dashboard::read(&db, &custom, selection, now).unwrap();
        assert_eq!(standard.trend, changed.trend, "total changed for {by:?}");
        assert_eq!(
            serde_json::to_value(&standard.ranking).unwrap(),
            serde_json::to_value(&changed.ranking).unwrap(),
            "ranking changed for {by:?}"
        );
        assert_eq!(
            serde_json::to_value(&standard.model_ranking).unwrap(),
            serde_json::to_value(&changed.model_ranking).unwrap(),
            "model ranking changed for {by:?}"
        );
        assert_eq!(
            standard.model_series, changed.model_series,
            "series changed for {by:?}"
        );
    }
}

#[test]
fn dashboard_rolling_range_ranks_and_totals_the_selected_window() {
    use toktock::{
        dashboard::{Dashboard, Selection},
        domain::Provider,
    };

    let (_dir, home, mut cfg) = setup();
    cfg.general.timezone = "UTC".parse().unwrap();
    cfg.ui.range = "24h".into();
    for (id, timestamp, model, total) in [
        ("previous", "2026-01-31T18:00:00Z", "model-b", 80),
        ("current", "2026-02-01T11:00:00Z", "model-a", 20),
    ] {
        let mut event: serde_json::Value = serde_json::from_str(&modern(id, total, total)).unwrap();
        event["timestamp"] = json!(timestamp);
        event["payload"]["model"] = json!(model);
        fs::write(
            home.root().join(format!("codex/{id}.jsonl")),
            format!("{event}\n"),
        )
        .unwrap();
    }
    scan(&home, &cfg, false).unwrap();
    let db = db::reader(&home.database(&cfg).unwrap()).unwrap();
    let now = "2026-02-01T12:00:00Z".parse().unwrap();
    let mut selection = Selection::new(&cfg);
    selection.provider = Some(Provider::Codex);
    let dashboard = Dashboard::read(&db, &cfg, selection.clone(), now).unwrap();

    assert_eq!(dashboard.trend.total, 100);
    assert_eq!(
        dashboard
            .ranking
            .iter()
            .map(|row| (row.name.as_str(), row.total, row.share))
            .collect::<Vec<_>>(),
        [("model-b", 80, 0.8), ("model-a", 20, 0.2)]
    );
    assert_eq!(
        dashboard
            .model_series
            .iter()
            .map(|bucket| bucket.iter().sum::<i64>())
            .collect::<Vec<_>>(),
        dashboard
            .series
            .iter()
            .map(|bucket| bucket.total)
            .collect::<Vec<_>>()
    );
    assert_eq!(
        dashboard
            .model_series
            .iter()
            .map(|bucket| bucket[0])
            .sum::<i64>(),
        80
    );
    assert_eq!(
        dashboard
            .model_series
            .iter()
            .map(|bucket| bucket[1])
            .sum::<i64>(),
        20
    );

    selection.model = Some("model-b".into());
    let filtered = Dashboard::read(&db, &cfg, selection, now).unwrap();
    assert_eq!(filtered.trend.total, 80);
    assert_eq!(filtered.ranking.len(), 1);
    assert_eq!(
        (filtered.ranking[0].name.as_str(), filtered.ranking[0].share),
        ("model-b", 1.0)
    );
    assert_eq!(
        filtered
            .model_series
            .iter()
            .map(|bucket| bucket[0])
            .sum::<i64>(),
        80
    );
}

#[test]
fn dashboard_model_layers_match_each_filtered_hour_and_ranking() {
    use toktock::{
        dashboard::{Dashboard, Selection},
        domain::Provider,
    };

    let (_dir, home, mut cfg) = setup();
    cfg.general.timezone = "UTC".parse().unwrap();
    cfg.ui.range = "24h".into();
    for (id, timestamp, model, total) in [
        ("early-a", "2026-01-31T18:00:00Z", "model-a", 80),
        ("early-b", "2026-01-31T18:00:00Z", "model-b", 20),
        ("late-a", "2026-02-01T11:00:00Z", "model-a", 10),
        ("late-b", "2026-02-01T11:00:00Z", "model-b", 90),
    ] {
        let mut event: serde_json::Value = serde_json::from_str(&modern(id, total, total)).unwrap();
        event["timestamp"] = json!(timestamp);
        event["payload"]["model"] = json!(model);
        fs::write(
            home.root().join(format!("codex/{id}.jsonl")),
            format!("{event}\n"),
        )
        .unwrap();
    }
    scan(&home, &cfg, false).unwrap();
    let db = db::reader(&home.database(&cfg).unwrap()).unwrap();
    let now = "2026-02-01T12:00:00Z".parse().unwrap();
    let mut selection = Selection::new(&cfg);
    selection.provider = Some(Provider::Codex);
    let dashboard = Dashboard::read(&db, &cfg, selection.clone(), now).unwrap();

    assert_eq!(dashboard.trend.total, 200);
    assert_eq!(dashboard.trend.events, 4);
    assert_eq!(
        dashboard
            .ranking
            .iter()
            .map(|row| (row.name.as_str(), row.total, row.share))
            .collect::<Vec<_>>(),
        [("model-b", 110, 0.55), ("model-a", 90, 0.45)]
    );
    let mut expected_models = vec![vec![0, 0]; 24];
    expected_models[5] = vec![20, 80];
    expected_models[22] = vec![90, 10];
    assert_eq!(dashboard.model_series, expected_models);
    let mut expected_totals = vec![0; 24];
    expected_totals[5] = 100;
    expected_totals[22] = 100;
    assert_eq!(
        dashboard
            .series
            .iter()
            .map(|bucket| bucket.total)
            .collect::<Vec<_>>(),
        expected_totals
    );
    assert_eq!(
        dashboard
            .model_series
            .iter()
            .map(|bucket| bucket.iter().sum::<i64>())
            .collect::<Vec<_>>(),
        dashboard
            .series
            .iter()
            .map(|bucket| bucket.total)
            .collect::<Vec<_>>()
    );

    selection.model = Some("model-a".into());
    let filtered = Dashboard::read(&db, &cfg, selection.clone(), now).unwrap();
    assert_eq!(filtered.trend.total, 90);
    assert_eq!(filtered.trend.events, 2);
    assert_eq!(
        filtered
            .ranking
            .iter()
            .map(|row| (row.name.as_str(), row.total, row.share))
            .collect::<Vec<_>>(),
        [("model-a", 90, 1.0)]
    );
    assert_eq!(filtered.model_series[5][0], 80);
    assert_eq!(filtered.model_series[22][0], 10);
    assert_eq!(filtered.series[5].total, 80);
    assert_eq!(filtered.series[22].total, 10);

    selection.provider = Some(Provider::ClaudeCode);
    let unmatched = Dashboard::read(&db, &cfg, selection, now).unwrap();
    assert_eq!((unmatched.trend.total, unmatched.trend.events), (0, 0));
    assert!(unmatched.ranking.is_empty());
    assert!(
        unmatched
            .model_series
            .iter()
            .all(|bucket| bucket.is_empty())
    );
}

#[test]
fn lord_howe_rolling_day_does_not_gain_a_twenty_fifth_hour_bucket() {
    use jiff::SignedDuration;
    use toktock::dashboard::{Dashboard, Selection};

    let (_dir, home, mut cfg) = setup();
    cfg.general.timezone = "Australia/Lord_Howe".parse().unwrap();
    cfg.ui.range = "24h".into();
    for (id, timestamp, total) in [
        ("start", "2026-10-03T04:00:00Z", 2),
        ("current", "2026-10-04T03:35:00Z", 3),
        ("end", "2026-10-04T04:00:00Z", 5),
    ] {
        let mut event: serde_json::Value = serde_json::from_str(&modern(id, total, total)).unwrap();
        event["timestamp"] = json!(timestamp);
        event["payload"]["model"] = json!("lord-howe-model");
        fs::write(
            home.root().join(format!("codex/{id}.jsonl")),
            format!("{event}\n"),
        )
        .unwrap();
    }
    scan(&home, &cfg, false).unwrap();
    let db = db::reader(&home.database(&cfg).unwrap()).unwrap();
    let dashboard = Dashboard::read(
        &db,
        &cfg,
        Selection::new(&cfg),
        "2026-10-04T03:35:00Z".parse().unwrap(),
    )
    .unwrap();

    assert_eq!(
        dashboard.window.end.duration_since(dashboard.window.start),
        SignedDuration::from_hours(24)
    );
    assert_eq!(dashboard.series.len(), 24);
    assert_eq!((dashboard.trend.total, dashboard.trend.events), (5, 2));
    assert_eq!(
        (dashboard.series[0].total, dashboard.series[23].total),
        (2, 3)
    );
    assert_eq!(
        dashboard
            .series
            .iter()
            .map(|bucket| bucket.total)
            .sum::<i64>(),
        5
    );
}
