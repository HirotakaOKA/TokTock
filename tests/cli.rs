use serde_json::Value;
use std::{fs, process::Command};
use tempfile::{TempDir, tempdir};

struct Portable {
    dir: TempDir,
}
impl Portable {
    fn new() -> Self {
        let dir = tempdir().unwrap();
        for (provider, dest) in [
            ("codex/records.jsonl", "base/sessions/2026/05/01/a.jsonl"),
            ("claude_code/assistant.jsonl", "cc/projects/anon/b.jsonl"),
        ] {
            let target = dir.path().join(dest);
            fs::create_dir_all(target.parent().unwrap()).unwrap();
            fs::copy(format!("tests/fixtures/{provider}"), target).unwrap();
        }
        Self { dir }
    }
    fn cmd(&self) -> Command {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_toktock"));
        cmd.arg("--home")
            .arg(self.dir.path())
            .current_dir(self.dir.path())
            .env("CODEX_HOME", self.dir.path().join("base"))
            .env("CLAUDE_CONFIG_DIR", self.dir.path().join("cc"));
        cmd
    }
    fn json(&self, args: &[&str]) -> Value {
        let out = self.cmd().args(args).output().unwrap();
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        let text = String::from_utf8(out.stdout).unwrap();
        assert!(!text.contains(self.dir.path().to_str().unwrap()));
        serde_json::from_str(&text).unwrap()
    }
}

#[test]
fn scan_restarts_and_uses_env_defaults_then_is_consistent_with_the_reader() {
    let app = Portable::new();
    assert_eq!(
        app.json(&["doctor", "--json"])["database"],
        "not_initialized"
    );
    assert!(!app.dir.path().join("data").exists());
    assert!(!app.dir.path().join("config").exists());
    for i in 0..10 {
        let state = app.json(&["scan", "--json"]);
        assert_eq!(state["total_tokens"], 2727);
        assert_eq!(state["events"], 3);
        if i > 0 {
            assert_eq!(state["stats"]["parsed_bytes"], 0)
        }
    }
    let summary = app.json(&["summary", "--at", "2026-05-01T01:00:00Z"]);
    assert_eq!(summary["today"]["total"], 2727);
    assert_eq!(summary["week"]["total"], 2727);
    assert_eq!(summary["month"]["total"], 2727);
    assert_eq!(summary["today"]["cache_read"], 2041);
    assert_eq!(summary["today"]["cache_write"], 560);
    assert_eq!(summary["today"]["reasoning"], 5);
    assert_eq!(summary["today"]["unknown_model_events"], 1);
    let codex = app.json(&[
        "summary",
        "--at",
        "2026-05-01T01:00:00Z",
        "--provider",
        "codex",
    ]);
    assert_eq!(codex["today"]["total"], 123);
    let sessions = app.json(&["sessions"]);
    assert_eq!(sessions.as_array().unwrap().len(), 2);
    assert_eq!(sessions[0]["session_key"].as_str().unwrap().len(), 32);
    assert_eq!(app.json(&["doctor", "--json"])["database"], "ok");
    let path = app.dir.path().join("config/config.toml");
    let raw = fs::read_to_string(&path).unwrap();
    fs::write(path, raw.replace("Asia/Tokyo", "America/New_York")).unwrap();
    let zoned = app.json(&["summary", "--at", "2026-05-01T12:00:00Z"]);
    assert_eq!(zoned["today"]["total"], 0);
    assert_eq!(zoned["week"]["total"], 2727);
    assert_eq!(zoned["month"]["total"], 0);
}

#[test]
fn logo_animation_keeps_legacy_settings_compatible_by_default() {
    let app = Portable::new();
    let home = toktock::config::Home::at(app.dir.path().to_owned()).unwrap();
    let path = home.config_path();
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(&path, "[ui]\nhover_expand = false\n").unwrap();
    let legacy = home.read().unwrap();
    assert!(legacy.ui.animate_logo);
    let mut paused = legacy.clone();
    paused.ui.animate_logo = false;
    home.save(&paused, &legacy).unwrap();
    assert_eq!(home.read().unwrap(), paused);
    assert_eq!(
        app.json(&["doctor", "--json"])["database"],
        "not_initialized"
    );
    home.save(&legacy, &paused).unwrap();
    assert_eq!(home.read().unwrap(), legacy);
    assert!(!fs::read_to_string(&path).unwrap().contains("animate_logo"));
    fs::write(&path, "[ui]\nanimate_logo = true\n").unwrap();
    assert!(home.read().unwrap().ui.animate_logo);
    for invalid in ["animate_logo = 'false'", "animate_logos = false"] {
        fs::write(&path, format!("[ui]\n{invalid}\n")).unwrap();
        assert!(home.read().is_err());
    }
}

#[test]
fn help_and_diagnostics_are_in_english() {
    let app = Portable::new();
    for (args, phrase) in [
        (vec!["--help"], "token usage"),
        (vec!["update", "--help"], "stable release"),
        (vec!["scan"], "Tokens"),
        (vec!["doctor"], "Last scan"),
    ] {
        let out = app.cmd().args(args).output().unwrap();
        assert!(out.status.success());
        let text = String::from_utf8(out.stdout).unwrap();
        assert!(text.contains(phrase), "{text}");
    }
}

#[test]
fn config_errors_are_diagnostic_and_do_not_echo_values() {
    let app = Portable::new();
    let dir = app.dir.path().join("config");
    fs::create_dir_all(&dir).unwrap();
    let path = dir.join("config.toml");
    let input = "[general]\ntimezone = 'sensitive-example'";
    fs::write(&path, input).unwrap();
    let out = app.cmd().arg("scan").output().unwrap();
    assert!(!out.status.success());
    let err = String::from_utf8(out.stderr).unwrap();
    assert!(err.contains("config.toml"));
    assert!(!err.contains("sensitive-example"));
    assert_eq!(fs::read_to_string(path).unwrap(), input);
}

#[test]
fn forced_exit_during_a_file_commit_keeps_the_previous_snapshot() {
    use std::{
        io::Write,
        process::Stdio,
        time::{Duration, Instant},
    };
    let app = Portable::new();
    app.json(&["scan", "--json"]);
    let path = app.dir.path().join("base/sessions/2026/05/01/a.jsonl");
    let mut f = std::io::BufWriter::new(fs::OpenOptions::new().append(true).open(&path).unwrap());
    let n = 18000;
    for id in 0..n {
        writeln!(f,r#"{{"type":"token_usage_record","timestamp":"2026-05-01T00:00:00Z","payload":{{"response_id":"fresh-{id}","thread_id":"alpha","model":"gpt-test","usage":{{"input_tokens":2,"cached_input_tokens":1,"reasoning_output_tokens":0,"output_tokens":1,"total_tokens":3}}}}}}"#).unwrap();
    }
    drop(f);
    let wal = app.dir.path().join("data/usage.sqlite3-wal");
    let mut child = app.cmd().arg("scan").stdout(Stdio::null()).spawn().unwrap();
    let deadline = Instant::now() + Duration::from_secs(45);
    loop {
        assert!(
            child.try_wait().unwrap().is_none(),
            "scan finished before its WAL could be observed"
        );
        if wal.metadata().is_ok_and(|m| m.len() > 65536) {
            break;
        }
        if Instant::now() > deadline {
            let _ = child.kill();
            let _ = child.wait();
            panic!("no WAL writes");
        }
        std::thread::sleep(Duration::from_millis(1));
    }
    child.kill().unwrap();
    child.wait().unwrap();
    let old = app.json(&["doctor", "--json"]);
    assert_eq!(old["database"], "ok");
    assert_eq!(old["collection"]["total_tokens"], 2727);
    let next = app.json(&["scan", "--json"]);
    assert_eq!(next["total_tokens"], 2727 + 3 * n);
    assert_eq!(app.json(&["scan", "--json"])["stats"]["parsed_bytes"], 0);
}

#[test]
fn terminal_snapshots_remain_plain_when_piped() {
    let app = Portable::new();
    let commands: &[&[&str]] = &[
        #[cfg(not(windows))]
        &[],
        &["tui"],
        &["tui", "--once"],
    ];
    for &args in commands {
        let result = app.cmd().args(args).output().unwrap();
        assert!(result.status.success());
        let text = String::from_utf8(result.stdout).unwrap();
        assert!(
            ["TokTock", "Today", "Week", "Month"]
                .into_iter()
                .all(|v| text.contains(v))
        );
        assert!(!text.contains('\x1b'));
    }
    assert!(!app.cmd().arg("config").output().unwrap().status.success());
}
