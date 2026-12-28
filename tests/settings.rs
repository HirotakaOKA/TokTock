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
fn period_starts_validate_defaults_and_round_trip() {
    let dir = tempdir().unwrap();
    let home = Home::at(dir.path().to_owned()).unwrap();
    let defaults = home.init().unwrap();
    assert_eq!(defaults.general.day_start.to_string(), "00:00");
    assert_eq!(defaults.general.week_start.to_string(), "Mon 00:00");
    assert_eq!(defaults.general.month_start.to_string(), "01 00:00");
    assert_eq!(defaults.general.year_start.to_string(), "01-01 00:00");

    let raw = "[general]\nday_start='23:00'\nweek_start='Sun 22:00'\nmonth_start='31 21:00'\nyear_start='02-29 20:00'\n";
    fs::write(home.config_path(), raw).unwrap();
    let changed = home.read().unwrap();
    assert_eq!(changed.general.day_start.to_string(), "23:00");
    assert_eq!(changed.general.week_start.to_string(), "Sun 22:00");
    assert_eq!(changed.general.month_start.to_string(), "31 21:00");
    assert_eq!(changed.general.year_start.to_string(), "02-29 20:00");
    home.save(&changed, &changed).unwrap();
    let saved = fs::read_to_string(home.config_path()).unwrap();
    for expected in [
        "day_start = \"23:00\"",
        "week_start = \"Sun 22:00\"",
        "month_start = \"31 21:00\"",
        "year_start = \"02-29 20:00\"",
    ] {
        assert!(saved.contains(expected), "missing {expected}");
    }
    assert_eq!(home.read().unwrap(), changed);

    for (name, value) in [
        ("day_start", "24:00"),
        ("day_start", "00:30"),
        ("week_start", "Monday 00:00"),
        ("week_start", "Mon 00:01"),
        ("month_start", "00 00:00"),
        ("month_start", "01 00:01"),
        ("year_start", "02-30 00:00"),
        ("year_start", "02-29 00:01"),
    ] {
        let invalid = format!("[general]\n{name}=\"{value}\"\n");
        fs::write(home.config_path(), &invalid).unwrap();
        assert!(home.read().is_err(), "accepted {name}={value}");
        assert_eq!(fs::read_to_string(home.config_path()).unwrap(), invalid);
    }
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

#[test]
fn motion_settings_preserve_legacy_opt_out_and_independent_limits() {
    let dir = tempdir().unwrap();
    let home = Home::at(dir.path().to_owned()).unwrap();
    let defaults = home.init().unwrap();
    let path = home.config_path();
    assert!(
        !fs::read_to_string(&path)
            .unwrap()
            .contains("logo_animation")
    );
    let external = "[ui]\nanimate_logo=false\n[quota]\nenabled=true\nhistory_days=47\n";
    for nested in [
        "",
        "[ui.logo_animation]\nenabled=true\n",
        "[ui.logo_animation]\nenabled=true\nloop=true\nreduced_motion=true\nfps=20\n\
         [ui.logo_animation.compact]\ncharacter_delay_ms=160\n\
         [ui.logo_animation.expanded]\ncharacter_duration_ms=840\n",
    ] {
        let text = format!("{external}{nested}");
        fs::write(&path, &text).unwrap();
        let cfg = home.init().unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), text);
        assert!(!cfg.ui.animate_logo && cfg.quota.enabled && cfg.quota.history_days == 47);
        let pulse = cfg.ui.logo_animation;
        assert_eq!(pulse.compact.character_duration_ms, 650);
        assert_eq!(pulse.expanded.character_delay_ms, 90);
        if nested.contains("fps") {
            assert_eq!(pulse.compact.character_delay_ms, 160);
            assert_eq!(pulse.expanded.character_duration_ms, 840);
            assert!(pulse.reduced_motion && pulse.r#loop);
        }
        home.save(&cfg, &cfg).unwrap();
        assert_eq!(home.read().unwrap(), cfg);
    }
    fs::write(&path, "[ui.logo_animation]\nenabled=false\n").unwrap();
    let paused = home.read().unwrap();
    assert!(!paused.ui.animate_logo);
    home.save(&paused, &paused).unwrap();
    let saved = fs::read_to_string(&path).unwrap();
    assert!(saved.contains("animate_logo = false") && !saved.contains("logo_animation"));
    home.save(&defaults, &paused).unwrap();
    assert!(!fs::read_to_string(path).unwrap().contains("logo_animation"));
}

#[test]
fn reject_unsafe_motion_values_without_mutation() {
    let dir = tempdir().unwrap();
    let home = Home::at(dir.path().to_owned()).unwrap();
    home.init().unwrap();
    for line in [
        "fps=0",
        "fps=31",
        "fps=19",
        "renderer='video'",
        "unknown=true",
        "compact.scale_amplitude=-0.12",
        "compact.scale_amplitude=nan",
        "compact.character_duration_ms=0",
        "compact.vertical_amplitude=0.3",
        "expanded.scale_amplitude=0.5",
        "expanded.vertical_amplitude=inf",
        "expanded.character_delay_ms=0",
        "reduced_motion='yes'",
    ] {
        let raw = format!("[ui.logo_animation]\n{line}\n");
        fs::write(home.config_path(), &raw).unwrap();
        assert!(home.init().is_err(), "{line}");
        assert_eq!(fs::read_to_string(home.config_path()).unwrap(), raw);
    }
}
