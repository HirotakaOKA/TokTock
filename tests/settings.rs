use std::fs;
use tempfile::tempdir;
use toktock::config::{Config, Home};

#[test]
fn defaults_and_non_destructive_validation() {
    let dir = tempdir().unwrap();
    let h = Home::at(dir.path().to_owned()).unwrap();
    assert_eq!(h.read().unwrap().general.timezone.to_string(), "Asia/Tokyo");
    assert!(!h.config_path().exists());
    let cfg = h.init().unwrap();
    assert!(!cfg.update.auto_download);
    assert_eq!(cfg.ui.compact_after_seconds, 8);
    assert_eq!(cfg.general.refresh_interval_seconds, 15);
    let initial = fs::read(h.config_path()).unwrap();
    let mut bad = cfg.clone();
    bad.general.refresh_interval_seconds = 0;
    assert!(h.save(&bad, &cfg).is_err());
    bad = cfg.clone();
    bad.storage.path = "../sessions/private.jsonl".into();
    assert!(h.save(&bad, &cfg).is_err());
    bad = cfg.clone();
    bad.collectors.codex.paths.push(".".into());
    assert!(h.save(&bad, &cfg).is_err());
    assert_eq!(fs::read(h.config_path()).unwrap(), initial);
    let mut changed = cfg.clone();
    changed.general.timezone = "UTC".parse().unwrap();
    h.save(&changed, &cfg).unwrap();
    assert_eq!(h.read().unwrap(), changed);
    assert!(h.save(&cfg, &cfg).is_err());
    fs::write(h.config_path(), "[general]\ntimezone = 'bad-example'").unwrap();
    assert!(h.init().is_err());
    assert!(
        fs::read_to_string(h.config_path())
            .unwrap()
            .contains("bad-example")
    );
}

#[test]
fn storage_never_overwrites_unrelated_files() {
    let dir = tempdir().unwrap();
    let h = Home::at(dir.path().to_owned()).unwrap();
    let mut cfg = Config::default();
    for name in [
        "",
        "data/../stray.sqlite3",
        "config/config.toml",
        "/tmp/usage.sqlite3",
        "data/usage.txt",
        "updates/pending.sqlite3",
    ] {
        cfg.storage.path = name.into();
        assert!(h.database(&cfg).is_err(), "{name}");
    }
    cfg.storage.path = "data/history.sqlite3".into();
    assert_eq!(
        h.database(&cfg).unwrap(),
        dir.path().join("data/history.sqlite3")
    );
}

#[test]
fn blocked_config_does_not_recreate_or_destroy_any_file() {
    let dir = tempdir().unwrap();
    let h = Home::at(dir.path().to_owned()).unwrap();
    let path = dir.path().join("config");
    fs::write(&path, b"existing").unwrap();
    assert!(h.init().is_err());
    assert_eq!(fs::read(&path).unwrap(), b"existing");
}

#[test]
fn a_failed_save_keeps_the_previous_settings_and_can_be_retried() {
    let dir = tempdir().unwrap();
    let home = Home::at(dir.path().to_owned()).unwrap();
    let original = home.init().unwrap();
    let before = fs::read(home.config_path()).unwrap();
    let mut changed = original.clone();
    changed.general.timezone = "UTC".parse().unwrap();

    #[cfg(windows)]
    let reader = {
        use std::os::windows::fs::OpenOptionsExt;
        fs::OpenOptions::new()
            .read(true)
            .share_mode(windows_sys::Win32::Storage::FileSystem::FILE_SHARE_READ)
            .open(home.config_path())
            .unwrap()
    };
    #[cfg(not(windows))]
    let blocker = dir.path().join("config/write.lock");
    #[cfg(not(windows))]
    fs::create_dir(&blocker).unwrap();

    let problem = home.save(&changed, &original).unwrap_err();
    assert_eq!(problem.to_string(), toktock::config::WRITABLE);
    assert_eq!(fs::read(home.config_path()).unwrap(), before);
    assert_eq!(home.read().unwrap(), original);
    #[cfg(windows)]
    drop(reader);
    #[cfg(not(windows))]
    fs::remove_dir(&blocker).unwrap();
    home.save(&changed, &original).unwrap();
    assert_eq!(home.read().unwrap(), changed);
}

#[test]
fn reject_network_roots_before_checking_for_files() {
    let mut cfg = Config::default();
    for dir in [
        r"\\host\share\logs",
        "//host/share/logs",
        r"/\host\share\logs",
        r"\/host\share\logs",
    ] {
        cfg.collectors.codex.paths = vec![dir.into()];
        assert!(cfg.validate().is_err());
        #[cfg(windows)]
        assert!(Home::at(dir.into()).is_err());
    }
}

#[test]
fn example_matches_current_defaults() {
    let example: Config = toml::from_str(include_str!("../config/config.example.toml")).unwrap();
    assert_eq!(example, Config::default());
}

#[test]
fn refuse_to_save_settings_too_large_to_read_back() {
    let dir = tempdir().unwrap();
    let home = Home::at(dir.path().to_owned()).unwrap();
    let cfg = home.init().unwrap();
    let mut changed = cfg.clone();
    let long_dir = dir
        .path()
        .join("d".repeat(4095 - dir.path().to_str().unwrap().len()));
    changed.collectors.codex.paths = vec![long_dir.clone(); 32];
    changed.collectors.claude_code.paths = vec![long_dir; 32];
    assert!(home.save(&changed, &cfg).is_err());
    assert_eq!(home.read().unwrap(), cfg);
}
