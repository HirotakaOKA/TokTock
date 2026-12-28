use serde_json::{Value, json};
use std::{
    fs,
    io::{BufRead, BufReader, Write},
    path::Path,
    process::{Child, Command, Stdio},
    sync::mpsc::{Receiver, channel},
    thread,
    time::Duration,
};
use tempfile::{TempDir, tempdir};

fn command(root: &Path) -> Command {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_toktock"));
    cmd.current_dir(root)
        .arg("--home")
        .arg(root)
        .env("CODEX_HOME", root.join("base"))
        .env("CLAUDE_CONFIG_DIR", root.join("cc"));
    cmd
}

fn cli(root: &Path, args: &[&str]) -> Value {
    let out = command(root).args(args).output().unwrap();
    assert!(out.status.success());
    serde_json::from_slice(&out.stdout).unwrap()
}

fn fixture() -> TempDir {
    let root = tempdir().unwrap();
    for (fixture, dest) in [
        ("codex/records.jsonl", "base/sessions/2026/05/01/a.jsonl"),
        (
            "claude_code/assistant.jsonl",
            "cc/projects/project-hidden/b.jsonl",
        ),
    ] {
        let target = root.path().join(dest);
        fs::create_dir_all(target.parent().unwrap()).unwrap();
        fs::copy(format!("tests/fixtures/{fixture}"), target).unwrap();
    }
    assert_eq!(cli(root.path(), &["scan", "--json"])["total_tokens"], 2727);
    root
}

struct Client {
    child: Child,
    output: Receiver<String>,
    id: u32,
}

impl Client {
    fn start(root: &Path) -> Self {
        let mut child = command(root)
            .arg("mcp")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let stdout = child.stdout.take().unwrap();
        let (tx, output) = channel();
        thread::spawn(move || {
            for line in BufReader::new(stdout).lines() {
                if tx.send(line.unwrap()).is_err() {
                    break;
                }
            }
        });
        let mut client = Client {
            child,
            output,
            id: 0,
        };
        let hello = client.request(
            "initialize",
            json!({
                "protocolVersion":"2025-11-25",
                "clientInfo":{"name":"test", "version":"1"},
                "capabilities":{}
            }),
        );
        let result = &hello["result"];
        assert_eq!(result["serverInfo"]["name"], "TokTock");
        assert!(result["capabilities"]["tools"].is_object());
        for key in ["prompts", "resources", "logging", "tasks"] {
            assert!(result["capabilities"].get(key).is_none());
        }
        client.write(json!({"jsonrpc":"2.0","method":"notifications/initialized"}));
        client
    }

    fn write(&mut self, request: Value) {
        writeln!(self.child.stdin.as_mut().unwrap(), "{request}").unwrap();
    }

    fn request(&mut self, method: &str, params: Value) -> Value {
        self.id += 1;
        self.write(json!({"jsonrpc":"2.0","id":self.id,"method":method,"params":params}));
        let line = self.output.recv_timeout(Duration::from_secs(15)).unwrap();
        for marker in [
            "sensitive-input",
            "project-hidden",
            "alpha",
            "bravo",
            "usage.sqlite3",
            "SELECT ",
        ] {
            assert!(!line.contains(marker));
        }
        let reply: Value = serde_json::from_str(&line).unwrap();
        assert_eq!(reply["jsonrpc"], "2.0");
        assert_eq!(reply["id"], self.id);
        reply
    }

    fn call(&mut self, name: &str, args: Value, error: bool) -> Value {
        let reply = self.request("tools/call", json!({"name":name,"arguments":args}));
        let result = &reply["result"];
        assert_eq!(result["isError"], error, "{reply}");
        let body = &result["structuredContent"];
        assert!(body.is_object());
        let text: Value =
            serde_json::from_str(result["content"][0]["text"].as_str().unwrap()).unwrap();
        assert_eq!(text, *body);
        for field in [
            "as_of_utc",
            "timezone",
            "period_start_utc",
            "period_end_utc",
            "data_quality",
            "last_scan_utc",
            "stale",
        ] {
            assert!(body.get(field).is_some(), "missing {field}");
        }
        if error {
            assert!(body["message"].is_string());
            assert!(result.to_string().len() < 2048);
        } else {
            assert!(body["as_of_utc"].is_string());
            assert!(body["stale"].is_boolean());
            if matches!(name, "get_codex_quota_status" | "get_codex_account_usage") {
                assert!(body["data_quality"].is_null());
                return body.clone();
            }
            assert!(body["data_quality"]["undated_events"].is_number());
            for field in [
                "retained_files",
                "excluded_tokens",
                "unallocated_tokens",
                "ambiguous_records",
                "turn_model_events",
                "unknown_session_events",
            ] {
                assert!(body["data_quality"][field].is_number(), "{field}");
            }
        }
        body.clone()
    }

    fn close(mut self) {
        drop(self.child.stdin.take());
        assert!(matches!(
            self.output.recv_timeout(Duration::from_secs(15)),
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected)
        ));
        assert!(self.child.wait().unwrap().success());
        assert_eq!(
            BufReader::new(self.child.stderr.take().unwrap())
                .lines()
                .count(),
            0
        );
    }
}

impl Drop for Client {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

#[test]
fn lists_only_closed_read_only_tools_and_never_initializes_an_empty_home() {
    let root = tempdir().unwrap();
    let mut client = Client::start(root.path());
    let list = client.request("tools/list", json!({}));
    let tools = list["result"]["tools"].as_array().unwrap();
    assert_eq!(tools.len(), 7);
    for name in [
        "get_usage_summary",
        "get_usage_timeseries",
        "get_usage_by_model",
        "get_session_usage",
        "get_collection_status",
        "get_codex_quota_status",
        "get_codex_account_usage",
    ] {
        let tool = tools.iter().find(|t| t["name"] == name).unwrap();
        assert_eq!(tool["annotations"]["readOnlyHint"], true);
        assert_eq!(tool["annotations"]["openWorldHint"], false);
        assert_eq!(tool["inputSchema"]["additionalProperties"], false);
        assert_eq!(tool["inputSchema"]["type"], "object");
    }
    client.call("get_collection_status", json!({}), true);
    let quota = client.call("get_codex_quota_status", json!({}), false);
    assert_eq!(quota["status"], "unavailable");
    assert!(quota["weekly"]["used_percent"].is_null() && quota["captured_at"].is_null());
    let account = client.call("get_codex_account_usage", json!({}), false);
    assert_eq!(account["status"], "unavailable");
    assert_eq!(account["precision"], "service_reported");
    assert!(account["summary"]["lifetime_tokens"].is_null());
    assert!(account["daily_usage_buckets"].is_null());
    for args in [
        json!({"refresh":true}),
        json!({"account_key":"other"}),
        json!({"provider":"claude_code"}),
    ] {
        client.call("get_codex_quota_status", args.clone(), true);
        client.call("get_codex_account_usage", args, true);
    }
    client.close();
    assert_eq!(fs::read_dir(root.path()).unwrap().count(), 0);
}

const SUMMARY: &str = "get_usage_summary";
const MODELS: &str = "get_usage_by_model";
const SERIES: &str = "get_usage_timeseries";
const SESSION: &str = "get_session_usage";
const STATUS: &str = "get_collection_status";
const START: &str = "2026-05-01T09:00:00+09:00";
const END: &str = "2026-05-01T03:00:00Z";

fn range() -> Value {
    json!({"period":"custom","from":START,"to":END})
}

#[test]
fn local_dashboard_settings_do_not_change_cli_or_mcp_reports() {
    let root = fixture();
    let read = || {
        let cli_report = cli(root.path(), &["summary", "--at", "2026-05-01T01:00:00Z"]);
        let mcp_report = Client::start(root.path()).call(SUMMARY, range(), false);
        assert_eq!(cli_report["week"]["total"], 2727);
        assert_eq!(mcp_report["totals"]["total"], 2727);
        (cli_report, mcp_report)
    };
    let (before_cli, before_mcp) = read();
    let home = toktock::config::Home::at(root.path().to_owned()).unwrap();
    let cfg = home.init().unwrap();
    let mut changed = cfg.clone();
    changed.ui.range = "year".into();
    changed.ui.provider = "codex".into();
    changed.general.day_start = "16:00".parse().unwrap();
    changed.general.week_start = "Fri 16:00".parse().unwrap();
    changed.general.month_start = "01 16:00".parse().unwrap();
    home.save(&changed, &cfg).unwrap();
    let (after_cli, after_mcp) = read();
    for key in [
        "today",
        "week",
        "month",
        "week_by_model",
        "week_by_provider",
    ] {
        assert!(!before_cli[key].is_null(), "{key}");
        assert_eq!(before_cli[key], after_cli[key]);
    }
    for key in [
        "period_start_utc",
        "period_end_utc",
        "totals",
        "by_model",
        "by_provider",
    ] {
        assert!(!before_mcp[key].is_null(), "{key}");
        assert_eq!(before_mcp[key], after_mcp[key]);
    }
}

#[test]
fn returns_shared_totals_shares_bucket_gaps_and_session_boundaries() {
    let root = fixture();
    let mut client = Client::start(root.path());
    let summary = client.call(SUMMARY, range(), false);
    assert_eq!(summary["period_start_utc"], "2026-05-01T00:00:00Z");
    assert_eq!(summary["period_end_utc"], END);
    assert_eq!(summary["timezone"], "Asia/Tokyo");
    assert_eq!(summary["totals"]["total"], 2727);
    assert_eq!(summary["totals"]["cache_read"], 2041);
    assert_eq!(summary["totals"]["cache_write"], 560);
    assert_eq!(summary["totals"]["reasoning"], 5);
    assert_eq!(summary["totals"]["unknown_model_events"], 1);
    assert_eq!(summary["by_provider"][0]["name"], "claude_code");
    assert_eq!(summary["by_provider"][0]["total"], 2604);
    assert_eq!(summary["by_provider"][1]["name"], "codex");
    assert_eq!(summary["by_model"][0]["name"], "claude-test");
    let mut ranked = range();
    ranked["limit"] = json!(1);
    let models = client.call(MODELS, ranked.clone(), false);
    assert_eq!(models["by_model"][1]["is_other"], true);
    assert_eq!(models["by_model"][1]["total"], 123);
    assert!((models["unknown_ratio"].as_f64().unwrap() - 13.0 / 2727.0).abs() < 1e-12);
    for (model, total, ratio) in [
        ("unknown", 13, 1.0),
        ("gpt-test", 110, 0.0),
        ("absent", 0, 0.0),
    ] {
        ranked["model"] = json!(model);
        let r = client.call(MODELS, ranked.clone(), false);
        assert_eq!(r["totals"]["total"], total);
        assert_eq!(r["unknown_ratio"], ratio);
    }

    let series = client.call(
        SERIES,
        json!({
            "from":START, "to":END,"provider":"codex","granularity":"hour","timezone":"UTC"
        }),
        false,
    );
    assert_eq!(series["timezone"], "UTC");
    assert_eq!(series["granularity"], "hour");
    assert_eq!(series["buckets"].as_array().unwrap().len(), 3);
    assert_eq!(series["buckets"][0]["total"], 123);
    assert_eq!(series["buckets"][1]["events"], 0);
    assert_eq!(series["data_gaps"]["empty_buckets"], 2);

    let sessions = cli(root.path(), &["sessions", "--provider", "codex"]);
    let key = &sessions[0]["session_key"];
    let session = client.call(
        SESSION,
        json!({"session_key":key,"provider":"codex"}),
        false,
    );
    assert_eq!(session["session"], sessions[0]);
    assert_eq!(session["period_start_utc"], "2026-05-01T00:00:01Z");
    assert_eq!(session["period_end_utc"], "2026-05-01T00:00:02.001Z");
    client.call(
        SESSION,
        json!({"session_key":key,"provider":"claude_code"}),
        true,
    );

    let status = client.call(STATUS, json!({}), false);
    assert!(status["period_start_utc"].is_null() && status["period_end_utc"].is_null());
    assert_eq!(status["last_scan_utc"], summary["last_scan_utc"]);
    assert_eq!(
        status["collection"],
        cli(root.path(), &["doctor", "--json"])["collection"]
    );
    for args in [
        json!({}),
        json!({"period":"week"}),
        json!({"period":"month"}),
    ] {
        let calendar = client.call(SUMMARY, args, false);
        let instant = |key: &str| {
            calendar[key]
                .as_str()
                .unwrap()
                .parse::<jiff::Timestamp>()
                .unwrap()
        };
        assert!(
            (instant("period_start_utc")..instant("period_end_utc"))
                .contains(&instant("as_of_utc"))
        );
    }
    client.close();
}

#[test]
fn rejects_extra_fields_wrong_types_ranges_and_unknown_tools_without_echoing() {
    let root = fixture();
    let mut client = Client::start(root.path());
    for (name, args) in [
        (STATUS, json!({"file":"sensitive-input"})),
        (STATUS, json!({"timezone":"UTC"})),
        (SUMMARY, json!({"period":"yesterday"})),
        (SUMMARY, json!({"from":START,"to":END})),
        (SUMMARY, json!({"period":"week","from":START})),
        (SUMMARY, json!({"period":"custom","from":START})),
        (
            SUMMARY,
            json!({"period":"custom","from":"2026-05-01T00:00:00","to":END}),
        ),
        (
            SUMMARY,
            json!({"period":"custom","from":"2026-05-01 00:00:00Z","to":END}),
        ),
        (
            SUMMARY,
            json!({"period":"custom","from":"2026-05-01T00:00:00Z[UTC]","to":END}),
        ),
        (
            SUMMARY,
            json!({"period":"custom","from":"2026-05-01T00:00Z","to":END}),
        ),
        (SUMMARY, json!({"timezone":"Etc/Unknown"})),
        (SUMMARY, json!({"period":"custom","from":END,"to":START})),
        (SUMMARY, json!({"period":"custom","from":START,"to":START})),
        (
            SUMMARY,
            json!({"period":"custom","from":START,"to":"2040-05-01T00:00:00Z"}),
        ),
        (SUMMARY, json!({"limit":3})),
        (SUMMARY, json!({"timezone":"sensitive-input"})),
        (SUMMARY, json!({"provider":"claude"})),
        (SUMMARY, json!({"provider":null})),
        (SUMMARY, json!({"provider":{"codex":null}})),
        (SUMMARY, json!({"timezone":{"UTC":null}})),
        (SUMMARY, json!({"model":"sensitive-input/path"})),
        (SUMMARY, json!({"model":{}})),
        (SUMMARY, json!({"model":""})),
        (SUMMARY, json!({"model":"a".repeat(97)})),
        (MODELS, json!({"limit":0})),
        (MODELS, json!({"limit":101})),
        (MODELS, json!({"limit":false})),
        (MODELS, json!({"limit":"10"})),
        (MODELS, json!({"limit":1.5})),
        (SERIES, json!({"from":START,"to":END})),
        (
            SERIES,
            json!({"from":START,"to":END,"granularity":"minutes"}),
        ),
        (
            SERIES,
            json!({"from":START,"to":END,"granularity":"hour","period":"custom"}),
        ),
        (
            SERIES,
            json!({"from":START,"to":"2026-08-01T00:00:00Z","granularity":"hour"}),
        ),
        (SESSION, json!({"session_key":"A".repeat(32)})),
        (SESSION, json!({"session_key":"0".repeat(31)})),
        (SESSION, json!({"session_key":"0".repeat(32)})),
        (
            SESSION,
            json!({"session_key":"0".repeat(32),"model":"sensitive-input"}),
        ),
        (SESSION, json!({})),
    ] {
        client.call(name, args, true);
    }
    for (method, params) in [
        (
            "tools/call",
            json!({"name":"sensitive-input","arguments":{}}),
        ),
        ("sensitive-input", json!({})),
        ("prompts/list", json!({})),
        ("resources/list", json!({})),
    ] {
        assert!(client.request(method, params)["error"].is_object());
    }
    let huge = client.request(
        "tools/call",
        json!({"name":SUMMARY,"arguments":{"model":"X".repeat(70_000)}}),
    );
    assert!(huge["error"].is_object());
    let max = client.call(SERIES,json!({"from":"2026-01-01T00:00:00Z","to":"2026-03-04T12:00:00Z","granularity":"hour","timezone":"UTC"}),false);
    assert_eq!(max["buckets"].as_array().unwrap().len(), 1500);
    client.close();
}

#[test]
fn reloads_visibility_settings_for_every_call_and_never_runs_a_scan() {
    let root = fixture();
    let mut client = Client::start(root.path());
    assert_eq!(
        client.call(SUMMARY, range(), false)["by_model"][0]["name"],
        "claude-test"
    );
    let config = root.path().join("config/config.toml");
    let hidden = "[mcp]\nhide_models = true\n[general]\ntimezone = 'Europe/Paris'\n";
    fs::write(&config, hidden).unwrap();
    fs::write(root.path().join("base/sessions/2026/05/01/a.jsonl"), "").unwrap();
    for name in [SUMMARY, MODELS] {
        let value = client.call(name, range(), false);
        assert_eq!(value["totals"]["total"], 2727);
        assert_eq!(value["timezone"], "Europe/Paris");
        assert_eq!(value["by_model"], json!([]));
        assert!(!value.to_string().contains("-test"));
        let mut filtered = range();
        filtered["model"] = json!("claude-test");
        let denied = client.call(name, filtered, true);
        assert!(!denied.to_string().contains("claude-test"));
    }
    client.call(
        SERIES,
        json!({"model":"sensitive-input","from":START,"to":END,"granularity":"month"}),
        true,
    );
    let key = cli(root.path(), &["sessions"])[0]["session_key"].clone();
    let session = client.call(SESSION, json!({"session_key":key}), false);
    assert!(!session.to_string().contains("-test"));
    assert!(
        !client
            .call(STATUS, json!({}), false)
            .to_string()
            .contains("-test")
    );
    assert_eq!(fs::read_to_string(&config).unwrap(), hidden);

    fs::write(&config, "[general]\ntimezone = 'sensitive-input'\n").unwrap();
    client.call(SUMMARY, range(), true);
    fs::write(&config, "[mcp]\nhide_models = false\n").unwrap();
    assert_eq!(
        client.call(SUMMARY, range(), false)["by_model"][0]["name"],
        "claude-test"
    );
    client.close();
}

#[test]
fn reads_only_committed_usage_during_a_writer_transaction() {
    let root = fixture();
    let db = root.path().join("data/usage.sqlite3");
    let mut writer = toktock::db::writer(&db).unwrap();
    let tx = writer
        .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
        .unwrap();
    tx.execute("DELETE FROM records", []).unwrap();
    tx.execute("UPDATE collection SET last_success_ms=NULL", [])
        .unwrap();
    let mut client = Client::start(root.path());
    let mut second = Client::start(root.path());
    for c in [&mut client, &mut second] {
        let result = c.call(SUMMARY, range(), false);
        assert_eq!(result["totals"]["total"], 2727);
        assert_eq!(result["by_provider"][0]["total"], 2604);
    }
    tx.commit().unwrap();
    for mut c in [client, second] {
        let result = c.call(SUMMARY, range(), false);
        assert_eq!(result["totals"]["total"], 0);
        assert_eq!(result["stale"], true);
        c.close();
    }
}

#[test]
fn reports_undated_usage_globally_and_only_counts_it_in_session_totals() {
    let root = fixture();
    let file = root.path().join("cc/projects/project-hidden/extra.jsonl");
    let row = json!({
        "type":"assistant","sessionId":"sensitive-input","requestId":"extra",
        "message":{"id":"extra","model":"other","stop_reason":"end_turn",
            "usage":{"input_tokens":3,"output_tokens":2}}
    });
    fs::write(file, format!("{row}\n")).unwrap();
    let state = cli(root.path(), &["scan", "--json"]);
    assert_eq!(state["undated_tokens"], 5);
    let sessions = cli(root.path(), &["sessions"]);
    let key = &sessions
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["undated_events"] == 1)
        .unwrap()["session_key"];
    let mut client = Client::start(root.path());
    let summary = client.call(SUMMARY, range(), false);
    assert_eq!(summary["totals"]["total"], 2727);
    assert_eq!(summary["data_quality"]["undated_events"], 1);
    assert_eq!(summary["data_quality"]["undated_tokens"], 5);
    let session = client.call(SESSION, json!({"session_key":key}), false);
    assert!(session["period_start_utc"].is_null() && session["period_end_utc"].is_null());
    assert_eq!(session["session"]["totals"]["total"], 5);
    client.close();
}

#[test]
fn never_publishes_invalid_labels_or_unhashed_parent_keys_from_damaged_data() {
    let root = fixture();
    let sessions = cli(root.path(), &["sessions", "--provider", "codex"]);
    let key = &sessions[0]["session_key"];
    let writer = toktock::db::writer(&root.path().join("data/usage.sqlite3")).unwrap();
    let mut client = Client::start(root.path());
    writer
        .execute(
            "UPDATE records SET model='sensitive-input/private',parent_key='sensitive-input'
         WHERE provider='codex'",
            [],
        )
        .unwrap();
    client.call(SUMMARY, range(), true);
    client.call(SESSION, json!({"session_key":key}), true);
    writer
        .execute(
            "UPDATE records SET provider='sensitive-input',model='known'",
            [],
        )
        .unwrap();
    client.call(SUMMARY, range(), true);
    client.close();
}
