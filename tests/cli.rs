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
