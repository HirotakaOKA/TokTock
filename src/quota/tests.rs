use super::{
    protocol::{Owner, Snapshot, provider},
    *,
};
use crate::config::{Config, Home};
use rusqlite::Connection;
use std::{
    cell::{Cell, RefCell},
    fs,
    path::{Path, PathBuf},
};

fn candidate_attempt(
    has_path: bool,
    limits_enabled: bool,
    path_owner: Result<()>,
    package: Option<&str>,
    same_home: bool,
) -> (Result<PathBuf>, Vec<PathBuf>, bool) {
    let opened = RefCell::new(Vec::new());
    let checked_package = Cell::new(false);
    let result = client::select_candidate(
        has_path.then(|| PathBuf::from("path-codex")),
        limits_enabled,
        |path| {
            opened.borrow_mut().push(path.to_owned());
            Ok(path.to_owned())
        },
        |path| {
            if path == Path::new("path-codex") {
                path_owner
            } else {
                Ok(())
            }
        },
        || {
            checked_package.set(true);
            package.map(PathBuf::from)
        },
        |_, _| same_home,
    );
    (result, opened.into_inner(), checked_package.get())
}

#[test]
fn packaged_cli_is_used_only_if_path_is_missing_or_legacy() {
    let path = PathBuf::from("path-codex");
    let registered = PathBuf::from("registered-codex");
    let package = Some("registered-codex");
    assert_eq!(
        candidate_attempt(true, true, Ok(()), package, true),
        (Ok(path.clone()), vec![path.clone()], false),
    );
    assert_eq!(
        candidate_attempt(true, true, Err(Issue::Incompatible), package, true),
        (Ok(registered.clone()), vec![path, registered.clone()], true),
    );
    assert_eq!(
        candidate_attempt(false, true, Ok(()), package, true),
        (Ok(registered.clone()), vec![registered], true),
    );
    assert_eq!(
        candidate_attempt(false, true, Ok(()), None, true),
        (Err(Issue::Missing), vec![], true),
    );
    assert_eq!(
        candidate_attempt(true, true, Err(Issue::Incompatible), None, true),
        (
            Err(Issue::Incompatible),
            vec![PathBuf::from("path-codex")],
            true
        ),
    );
    assert_eq!(
        candidate_attempt(false, false, Ok(()), package, true),
        (Err(Issue::Missing), vec![], false),
    );
}

#[test]
fn packaged_cli_cannot_bypass_identity_or_transport_failures() {
    let path = PathBuf::from("path-codex");
    let registered = PathBuf::from("registered-codex");
    let package = Some("registered-codex");
    for issue in [
        Issue::SignedOut,
        Issue::Provider,
        Issue::Identity,
        Issue::Changed,
        Issue::Unsupported,
        Issue::Protocol,
        Issue::Unavailable,
        Issue::Network,
        Issue::Timeout,
        Issue::Closed,
    ] {
        assert_eq!(
            candidate_attempt(true, true, Err(issue), package, true),
            (Err(issue), vec![path.clone()], false),
        );
    }
    assert_eq!(
        candidate_attempt(true, false, Err(Issue::Incompatible), package, true),
        (Ok(path.clone()), vec![path.clone()], false),
    );
    assert_eq!(
        candidate_attempt(
            true,
            true,
            Err(Issue::Incompatible),
            Some("path-codex"),
            true
        ),
        (Err(Issue::Incompatible), vec![path.clone()], true),
    );
    assert_eq!(
        candidate_attempt(true, true, Err(Issue::Incompatible), package, false),
        (Err(Issue::Identity), vec![path, registered], true),
    );
}

#[test]
fn broken_registered_cli_reports_its_launch_failure() {
    let path = PathBuf::from("path-codex");
    let package = PathBuf::from("registered-codex");
    let mut opened = Vec::new();
    let result = client::select_candidate(
        Some(path.clone()),
        true,
        |exe| {
            opened.push(exe.to_owned());
            if exe == package.as_path() {
                Err(Issue::Start)
            } else {
                Ok(())
            }
        },
        |_| Err(Issue::Incompatible),
        || Some(package.clone()),
        |_, _| true,
    );
    assert_eq!(result, Err(Issue::Start));
    assert_eq!(opened, vec![path, package]);
}

fn owner(user: &str, workspace: &str) -> Owner {
    Owner::managed(&json!({
        "activeSessionId":"login", "sessions":[{"sessionId":"login","isActive":true,
            "userId":user,"selectedWorkspaceAccountId":workspace,"email":"hidden@example.invalid"}]
    }))
    .unwrap()
}

fn sample() -> Value {
    json!({"accountId":"north","rateLimits":{"limitId":"another","primary":{"usedPercent":1,"windowDurationMins":10080}},
        "rateLimitsByLimitId":{
            "codex":{"limitId":"codex","primary":{"usedPercent":68,"windowDurationMins":10080,"resetsAt":1200000},
                "secondary":{"usedPercent":21,"windowDurationMins":300,"resetsAt":5400}},
            "another":{"primary":{"usedPercent":91,"windowDurationMins":120,"resetsAt":5000}}
        }, "ordinaryUsageAllowed":false
    })
}

#[test]
fn select_codex_by_id_then_by_duration_in_either_order() {
    let key = owner("a", "north");
    let mut r = sample();
    let check = |r: &Value| {
        let v = Snapshot::read(&key, r).unwrap().view(1);
        assert_eq!(v.weekly.unwrap().used_percent, Some(68));
        assert_eq!(v.short_term.unwrap().used_percent, Some(21));
        assert_eq!(v.ordinary_allowed, Some(false));
        assert_eq!(v.reached, None);
    };
    check(&r);
    let standard = &mut r["rateLimitsByLimitId"]["codex"];
    let short = standard["secondary"].take();
    standard["secondary"] = standard["primary"].take();
    standard["primary"] = short;
    check(&r);
    r["rateLimitsByLimitId"]
        .as_object_mut()
        .unwrap()
        .remove("codex");
    let v = Snapshot::read(&key, &r).unwrap().view(1);
    assert!(v.weekly.is_none() && v.short_term.is_none() && v.ordinary_allowed.is_none());
    r["rateLimitsByLimitId"] = Value::Null;
    assert_eq!(Snapshot::read(&key, &r).unwrap().view(1).weekly, None);
    r["rateLimits"]["limitId"] = Value::Null;
    assert_eq!(
        Snapshot::read(&key, &r)
            .unwrap()
            .view(1)
            .weekly
            .unwrap()
            .used_percent,
        Some(1)
    );
}

#[test]
fn missing_and_ambiguous_are_never_zero_or_another_bucket() {
    let key = owner("a", "north");
    let mut r = sample();
    let view = |r: &Value| Snapshot::read(&key, r).unwrap().view(10);
    let map = "rateLimitsByLimitId";
    r[map]["codex"]["secondary"] = Value::Null;
    assert_eq!(view(&r).short_term, None);
    assert_eq!(view(&r).weekly.unwrap().used_percent, Some(68));
    r[map]["codex"]["secondary"] = r[map]["codex"]["primary"].clone();
    assert_eq!(view(&r).weekly, None);
    r[map]["codex"]["secondary"] = json!({"usedPercent":4});
    r[map]["codex"]["primary"]["usedPercent"] = Value::Null;
    let missing = view(&r).json(Quota::default(), Timestamp::from_second(10).unwrap());
    assert!(missing["weekly"]["used_percent"].is_null());
    assert!(missing["weekly"]["remaining_percent"].is_null());
    assert!(missing["short_term"]["used_percent"].is_null());
    assert_eq!(missing["status"], "unavailable");
    for value in [json!(101), json!(-1), json!("68%"), json!(4.5)] {
        r[map]["codex"]["primary"]["usedPercent"] = value;
        assert!(Snapshot::read(&key, &r).is_err());
    }
    for id in ["sk-fixture", "ghp_fixture", "private@example.invalid"] {
        let mut protected = sample();
        protected[map][id] = json!({"primary":{"usedPercent":10,"windowDurationMins":300}});
        assert!(Snapshot::read(&key, &protected).is_err());
    }
    r[map]["codex"] = json!({"limitId":"wrong"});
    assert!(Snapshot::read(&key, &r).is_err());
    assert!(Snapshot::read(&key, &json!({"accountId":"north","other":{}})).is_err());
}

#[test]
fn official_gate_is_independent_of_percentage_and_expiry() {
    let key = owner("a", "north");
    for used in [0, 68, 100] {
        let data = json!({"accountId":"north","rateLimits":{
            "primary":{"windowDurationMins":10080,"usedPercent":used,"resetsAt":111},
            "rateLimitReachedType":"workspace_member_credits_depleted"
        },"ordinaryUsageAllowed":false});
        let view = Snapshot::read(&key, &data).unwrap().view(100);
        for (now, state) in [
            (110, "available"),
            (111, "stale"),
            (112, "stale"),
            (99, "stale"),
        ] {
            let value = view.json(Quota::default(), Timestamp::from_second(now).unwrap());
            assert_eq!(value["status"], state);
            assert_eq!(value["weekly"]["used_percent"], used);
            assert_eq!(value["weekly"]["remaining_percent"], 100 - used);
            assert_eq!(value["weekly"]["remaining_seconds"], (111 - now).max(0));
            assert_eq!(value["ordinary_usage_allowed"], false);
            assert_eq!(
                value["rate_limit_reached_type"],
                "workspace_member_credits_depleted"
            );
        }
    }
    let view = Snapshot::read(&key, &sample()).unwrap().view(120);
    assert_eq!(view.status(Quota::default(), 1019), Status::Available);
    assert_eq!(view.status(Quota::default(), 1020), Status::Stale);
}

#[test]
fn only_managed_openai_with_consistent_user_and_workspace_is_eligible() {
    for config in [
        json!({"model_provider":null}),
        json!({"model_provider":"openai","chatgpt_base_url":"https://chatgpt.com/backend-api/"}),
    ] {
        provider(&json!({"config":config})).unwrap();
    }
    for config in [
        json!({}),
        json!({"model_provider":"gateway"}),
        json!({"model_provider":null,"gateway":{}}),
        json!({"model_provider":"openai","chatgpt_base_url":"https://chatgpt.com.example.invalid"}),
        json!({"model_provider":"openai","model_providers":{"openai":{"usage_url":"private"}}}),
        json!({"model_provider":null,"profile":"p","profiles":{"p":{"model_provider":"other"}}}),
    ] {
        assert!(provider(&json!({"config":config})).is_err());
    }
    let a = owner("u", "north");
    assert!(a != owner("u", "south") && a != owner("v", "north"));
    let mut account = json!({"requiresOpenaiAuth":true,"userId":"u","account":{"type":"chatgpt"},
        "workspaceRouting":{"chatgptAccountId":"north","backendOrigin":"https://chatgpt.com"}});
    assert!(Owner::account(&account).unwrap().matches_session(&a));
    account["workspaceRouting"]["chatgptAccountId"] = json!("south");
    assert!(!Owner::account(&account).unwrap().matches_session(&a));
    account["workspaceRouting"] = Value::Null;
    assert!(Owner::account(&account).is_err());
    account["account"]["type"] = json!("apiKey");
    assert_eq!(Owner::account(&account).err(), Some(Issue::Provider));
    for id in [json!("south"), json!("hidden@example.invalid"), json!(42)] {
        let mut r = sample();
        r["accountId"] = id;
        assert!(Snapshot::read(&a, &r).is_err());
    }
    assert!(Owner::managed(&json!({"activeSessionId":"login","sessions":[{"isActive":true,"sessionId":"login","selectedWorkspaceAccountId":"north","email":"hidden@example.invalid"}]})).is_err());
}

#[test]
fn nullable_limit_owner_keeps_windows_and_checks_any_present_user() {
    let key = owner("u", "north");
    let mut data = sample();
    data["accountId"] = Value::Null;
    assert_eq!(
        Snapshot::read(&key, &data)
            .unwrap()
            .view(1)
            .weekly
            .unwrap()
            .used_percent,
        Some(68)
    );
    data.as_object_mut().unwrap().remove("accountId");
    data["userId"] = json!("u");
    assert_eq!(
        Snapshot::read(&key, &data)
            .unwrap()
            .view(1)
            .short_term
            .unwrap()
            .used_percent,
        Some(21)
    );
    data["userId"] = json!("different-user");
    assert!(Snapshot::read(&key, &data).is_err());
}

#[test]
fn demand_cycle_uses_stored_week_and_extends_to_full_usage() {
    let temp = tempfile::tempdir().unwrap();
    let home = Home::at(temp.path().into()).unwrap();
    let key = owner("alice-private", "north");
    let cfg = Quota {
        demand_lookback_minutes: 15,
        ..Quota::default()
    };
    let mut data = sample();
    for (at, used) in [(600000, 4), (999400, 31), (1000000, 32)] {
        data["rateLimitsByLimitId"]["codex"]["primary"]["usedPercent"] = json!(used);
        store::save(&home, &key, &Snapshot::read(&key, &data).unwrap(), at, cfg).unwrap();
    }
    let mut view = store::load(&home, &key, cfg).unwrap().unwrap();
    let (plot, bounds) = view.cycle_chart(cfg, 1000000, true);
    assert_eq!(bounds, Some((595200, 1200000)));
    assert_eq!(plot.segments.len(), 2);
    assert_eq!(plot.segments[0][0].at, 600000);
    let recent = view.demand_chart(cfg, 1000000, true, 900, 21600);
    let (start, end) = plot.projection.unwrap();
    let (prior, limited) = recent.projection.unwrap();
    assert_eq!(start, prior);
    assert_eq!((limited.at, limited.used), (1021600, 68.0));
    assert_eq!((end.at, end.used), (1040800, 100.0));
    assert_eq!(
        (end.used - start.used) * (limited.at - start.at) as f64,
        (limited.used - start.used) * (end.at - start.at) as f64
    );
    assert_eq!(recent.segments.len(), 1);
    assert_eq!(view.cycle_chart(cfg, 1200000, true).1, None);
    view.weekly.as_mut().unwrap().resets_at = None;
    assert_eq!(view.cycle_chart(cfg, 1000000, true).1, None);
    view.short_term.as_mut().unwrap().resets_at = Some(1001800);
    assert_eq!(
        view.cycle_chart(cfg, 1000000, false).1,
        Some((983800, 1001800))
    );
}

#[test]
fn transactional_history_dedup_isolation_retention_and_failed_refresh() {
    let temp = tempfile::tempdir().unwrap();
    let home = Home::at(temp.path().into()).unwrap();
    let a = owner("alice-private", "north");
    let b = owner("bob-private", "north");
    let c = owner("alice-private", "south");
    let data = sample();
    let mut second = data.clone();
    second["rateLimitsByLimitId"]["codex"]["secondary"] = Value::Null;
    let save = |who: &Owner, v: &Value, t| {
        store::save(
            &home,
            who,
            &Snapshot::read(who, v).unwrap(),
            t,
            Quota {
                history_days: 2,
                ..Quota::default()
            },
        )
        .unwrap()
    };
    assert!(store::load(&home, &a, Quota::default()).unwrap().is_none());
    let file = temp.path().join("data/codex-quota.sqlite");
    assert!(!file.exists());
    let original = save(&a, &data, 100);
    assert_eq!(original, save(&a, &data, 100));
    save(&a, &data, 200);
    let db = Connection::open(&file).unwrap();
    let count = |query: &str| db.query_row(query, [], |r| r.get::<_, i64>(0)).unwrap();
    assert_eq!(count("SELECT count(*) FROM snapshots"), 1);
    assert_eq!(
        count("SELECT count(*) FROM quota_history WHERE captured_at=200 AND first_seen_at=100"),
        3
    );
    assert_eq!(
        count(
            "SELECT count(*) FROM quota_history WHERE window_kind='unknown' AND window_minutes=120 AND used_percent=91"
        ),
        1
    );
    assert_eq!(
        count(
            "SELECT count(*) FROM quota_history WHERE limit_id='codex' AND window_kind='weekly' AND resets_at=1200000"
        ),
        1
    );
    assert!(
        store::load(&home, &b, Quota::default()).unwrap().is_none()
            && store::load(&home, &c, Quota::default()).unwrap().is_none()
    );
    save(&b, &second, 200);
    assert!(
        store::load(&home, &b, Quota::default())
            .unwrap()
            .unwrap()
            .short_term
            .is_none()
    );
    assert!(
        store::load(&home, &a, Quota::default())
            .unwrap()
            .unwrap()
            .short_term
            .is_some()
    );
    store::failure(&home, &a).unwrap();
    let old = store::load(&home, &a, Quota::default()).unwrap().unwrap();
    assert_eq!(old.captured_at, Some(200));
    assert_eq!(old.status(Quota::default(), 201), Status::Stale);
    assert_eq!(
        store::load(&home, &b, Quota::default())
            .unwrap()
            .unwrap()
            .status(Quota::default(), 201),
        Status::Available
    );
    save(&a, &second, 200);
    assert!(
        store::load(&home, &a, Quota::default())
            .unwrap()
            .unwrap()
            .short_term
            .is_none()
    );
    save(&a, &data, 200);
    assert_eq!(count("SELECT count(*) FROM snapshots"), 3);
    assert_eq!(count("SELECT count(*) FROM pragma_foreign_key_check"), 0);
    assert_eq!(
        store::load(&home, &a, Quota::default())
            .unwrap()
            .unwrap()
            .status(Quota::default(), 202),
        Status::Available
    );
    save(&a, &data, 180000);
    assert_eq!(count("SELECT count(*) FROM snapshots"), 1);
    assert_eq!(count("SELECT count(*) FROM windows"), 3);
    drop(db);
    let bytes = fs::read(file).unwrap();
    for forbidden in [
        "alice-private",
        "bob-private",
        "example.invalid",
        "north",
        "rateLimitsByLimitId",
    ] {
        assert!(
            !bytes
                .windows(forbidden.len())
                .any(|v| v == forbidden.as_bytes())
        )
    }
}

#[test]
fn settings_are_opt_in_and_existing_configs_remain_readable() {
    let mut cfg = Config::default();
    assert!(!cfg.quota.enabled);
    assert!(!cfg.quota.account_usage);
    let s = toml::to_string(&cfg).unwrap();
    assert!(!s.contains("[quota]"));
    assert_eq!(toml::from_str::<Config>(&s).unwrap(), cfg);
    cfg.quota.enabled = true;
    cfg.validate().unwrap();
    assert!(!toml::to_string(&cfg).unwrap().contains("account_usage"));
    cfg.quota.account_usage = true;
    assert!(
        toml::to_string(&cfg)
            .unwrap()
            .contains("account_usage = true")
    );
    for (refresh, days, warn, critical) in [
        (29, 1, 15, 80),
        (3601, 1, 70, 90),
        (30, 0, 70, 90),
        (300, 30, 90, 80),
        (300, 30, 1, 101),
    ] {
        cfg.quota = Quota {
            enabled: true,
            account_usage: false,
            refresh_interval_seconds: refresh,
            history_days: days,
            warning_percent: warn,
            critical_percent: critical,
            ..Quota::default()
        };
        assert!(cfg.validate().is_err());
    }
}

#[test]
fn account_usage_preserves_nullable_counts_and_validates_days() {
    let mut response = json!({
        "summary":{"lifetimeTokens":null,"peakDailyTokens":0},
        "dailyUsageBuckets":[
            {"startDate":"2026-07-02","tokens":null},
            {"startDate":"2026-07-01","tokens":0}
        ]
    });
    let view = AccountView {
        usage: Some(account::Usage::read(response.clone()).unwrap()),
        captured_at: Some(100),
        issue: None,
    };
    let cfg = Quota {
        account_usage: true,
        ..Quota::default()
    };
    let now = Timestamp::from_second(100).unwrap();
    let value = view.json(cfg, now);
    assert_eq!(value["status"], "available");
    assert_eq!(value["summary"]["peak_daily_tokens"], 0);
    assert!(value["summary"]["lifetime_tokens"].is_null());
    assert_eq!(value["daily_usage_buckets"][0]["tokens"], 0);
    assert!(value["daily_usage_buckets"][1]["tokens"].is_null());
    assert_eq!(view.status(cfg, 1000), Status::Stale);
    assert!(view.json(Quota::default(), now)["daily_usage_buckets"].is_null());
    response["dailyUsageBuckets"][0]["startDate"] = json!("2026-07-01");
    assert!(account::Usage::read(response.clone()).is_err());
    response["dailyUsageBuckets"][0]["startDate"] = json!("2026-02-29");
    assert!(account::Usage::read(response.clone()).is_err());
    response["dailyUsageBuckets"] = Value::Null;
    response["summary"]["peakDailyTokens"] = json!(-1);
    assert!(account::Usage::read(response).is_err());
    let no_values = AccountView {
        usage: Some(account::Usage::read(json!({"summary":{}, "dailyUsageBuckets":null})).unwrap()),
        ..view
    };
    assert_eq!(no_values.status(cfg, 100), Status::Unavailable);
}

#[test]
fn bad_storage_and_foreign_databases_remain_untouched() {
    let root = tempfile::tempdir().unwrap();
    let home = Home::at(root.path().into()).unwrap();
    let key = owner("u", "north");
    let data = Snapshot::read(&key, &sample()).unwrap();
    let file = root.path().join("data/codex-quota.sqlite");
    fs::create_dir(file.parent().unwrap()).unwrap();
    let db = Connection::open(&file).unwrap();
    db.execute_batch(
        "CREATE TABLE foreign_content(id INTEGER);INSERT INTO foreign_content VALUES(1);",
    )
    .unwrap();
    drop(db);
    let before = fs::read(&file).unwrap();
    assert!(store::load(&home, &key, Quota::default()).is_err());
    assert!(
        store::save(
            &home,
            &key,
            &data,
            100,
            Quota {
                history_days: 7,
                ..Quota::default()
            }
        )
        .is_err()
    );
    assert_eq!(fs::read(&file).unwrap(), before);
}

#[test]
fn rollback_preserves_prior_snapshot_even_if_history_was_being_trimmed() {
    let root = tempfile::tempdir().unwrap();
    let home = Home::at(root.path().into()).unwrap();
    let key = owner("u", "north");
    let data = Snapshot::read(&key, &sample()).unwrap();
    let original = store::save(
        &home,
        &key,
        &data,
        100,
        Quota {
            history_days: 1,
            ..Quota::default()
        },
    )
    .unwrap();
    let db = Connection::open(root.path().join("data/codex-quota.sqlite")).unwrap();
    db.execute_batch("CREATE TRIGGER interrupted BEFORE INSERT ON windows BEGIN SELECT RAISE(ABORT, 'fixture'); END;").unwrap();
    assert!(
        store::save(
            &home,
            &key,
            &data,
            100000,
            Quota {
                history_days: 1,
                ..Quota::default()
            }
        )
        .is_err()
    );
    assert_eq!(
        store::load(&home, &key, Quota::default()).unwrap().unwrap(),
        original
    );
}

#[test]
fn empty_map_can_still_carry_an_explicit_single_bucket_but_wrong_user_is_rejected() {
    let key = owner("u", "north");
    let mut data = sample();
    data["rateLimits"] = data["rateLimitsByLimitId"]["codex"].take();
    data["rateLimitsByLimitId"] = json!({});
    assert_eq!(
        Snapshot::read(&key, &data)
            .unwrap()
            .view(20)
            .weekly
            .unwrap()
            .used_percent,
        Some(68)
    );
    data["userId"] = json!("different-user");
    assert!(Snapshot::read(&key, &data).is_err());
}

#[test]
fn short_term_forecast_uses_official_history_and_separates_other_accounts_and_windows() {
    let dir = tempfile::tempdir().unwrap();
    let home = Home::at(dir.path().to_owned()).unwrap();
    let north = owner("user", "north");
    let south = owner("user", "south");
    let cfg = Quota {
        enabled: true,
        five_hour_cap_percent: 90,
        weekly_cap_percent: 25,
        ..Quota::default()
    };
    let now = 1_800_000_000;
    let reset = now + 7200;
    let put = |who: &Owner, at, used, reset| {
        let data = json!({"accountId":if who == &north { "north" } else { "south" },"rateLimits":{"limitId":"codex",
            "primary":{"usedPercent":25,"windowDurationMins":10080,"resetsAt":now+86400},
            "secondary":{"usedPercent":used,"windowDurationMins":300,"resetsAt":reset}
        }});
        store::save(&home, who, &Snapshot::read(who, &data).unwrap(), at, cfg).unwrap()
    };
    for n in 0..=7 {
        put(&north, now - (7 - n) * 600, 44 + n * 3, reset);
        put(&south, now - (7 - n) * 600 + 1, 91, reset);
    }
    let view = store::load(&home, &north, cfg).unwrap().unwrap();
    let f = view.forecast(cfg, now, false);
    assert_eq!(f.evidence, Evidence::Ready);
    assert_eq!(f.short.unwrap().pp_per_hour, 18.0);
    assert_eq!(f.medium.unwrap().pp_per_hour, 18.0);
    assert_eq!(f.projected_used_percent, Some(100.0));
    assert_eq!(f.cap_arrival, Arrival::BeforeReset(now + 5000));
    assert_eq!(f.service_arrival, Arrival::BeforeReset(now + 7000));
    assert_eq!(f.safe_pp_per_hour, Some(12.5));
    assert!((f.demand_index.unwrap() - 144.0).abs() < 0.001);
    assert!((f.reduction_percent.unwrap() - 30.55556).abs() < 0.001);
    let weekly = view.forecast(cfg, now, true);
    assert!(weekly.cap_reached);
    assert_eq!(weekly.evidence, Evidence::InsufficientHistory);
    assert_eq!(
        view.forecast(cfg, now + 900, false).evidence,
        Evidence::Stale
    );

    let corrected = put(&north, now + 60, 64, reset);
    assert_eq!(
        corrected.forecast(cfg, now + 60, false).evidence,
        Evidence::InsufficientHistory
    );
    let reset_changed = put(&north, now + 120, 3, now + 10000);
    assert_eq!(
        reset_changed.forecast(cfg, now + 120, false).evidence,
        Evidence::InsufficientHistory
    );
    let south = store::load(&home, &south, cfg).unwrap().unwrap();
    assert_eq!(
        south.forecast(cfg, now + 1, false).projected_used_percent,
        Some(91.0)
    );
}

#[test]
fn quota_forecast_breaks_on_missing_windows_gaps_and_clock_reversal() {
    let cfg = Quota::default();
    let now = 1_800_000_000;
    let window = |n| Window {
        used_percent: Some(n),
        resets_at: Some(now + 3600),
        window_duration_mins: Some(300),
    };
    let obs = |n: Option<u8>, seconds| forecast::Sample {
        first: now - seconds,
        last: now - seconds,
        window: n.map(window),
    };
    let mut view = View {
        captured_at: Some(now),
        short_term: Some(window(42)),
        ..View::default()
    };
    for barrier in [
        obs(None, 600),
        obs(Some(40), 1200),
        obs(Some(40), -20),
        obs(Some(43), 600),
    ] {
        view.history[1] = vec![obs(Some(42), 0), barrier, obs(Some(35), 1400)];
        assert_eq!(
            view.forecast(cfg, now, false).evidence,
            Evidence::InsufficientHistory
        );
    }
    view.history[1] = vec![obs(Some(42), 0), obs(Some(40), 600), obs(Some(40), 1200)];
    assert_eq!(view.forecast(cfg, now, false).evidence, Evidence::Ready);

    view.history[1] = vec![forecast::Sample {
        first: now - 1800,
        last: now,
        window: Some(window(42)),
    }];
    assert_eq!(
        view.forecast(cfg, now, false).evidence,
        Evidence::InsufficientHistory
    );

    let exact = View {
        captured_at: Some(now),
        short_term: Some(Window {
            resets_at: Some(now),
            ..window(42)
        }),
        ..View::default()
    };
    assert_eq!(exact.forecast(cfg, now, false).evidence, Evidence::ResetDue);
    let unknown = View {
        captured_at: Some(now),
        short_term: Some(Window {
            resets_at: None,
            ..window(42)
        }),
        ..View::default()
    };
    assert_eq!(
        unknown.forecast(cfg, now, false).evidence,
        Evidence::ResetUnknown
    );
}

#[test]
fn demand_chart_stops_actuals_at_the_latest_read_and_caps_the_projection() {
    let now = 1_800_000_000;
    let cfg = Quota {
        refresh_interval_seconds: 300,
        ..Quota::default()
    };
    let window = |used_percent, resets_at| Window {
        used_percent: Some(used_percent),
        resets_at: Some(resets_at),
        window_duration_mins: Some(300),
    };
    let sample = |seconds, window| forecast::Sample {
        first: now - seconds,
        last: now - seconds,
        window,
    };
    let mut view = View {
        short_term: Some(window(88, now + 900)),
        captured_at: Some(now),
        ..View::default()
    };
    view.history[1] = vec![
        sample(600, Some(window(78, now + 900))),
        sample(1200, Some(window(94, now - 900))),
    ];
    let plot = view.demand_chart(cfg, now + 60, false, 1800, 1800);
    assert_eq!(plot.now, now + 60);
    assert_eq!(plot.segments.len(), 2, "a reset must break the solid line");
    let (from, to) = plot
        .projection
        .expect("same-cycle observations yield a slope");
    assert_eq!((from.at, from.used), (now, 88.0));
    assert_eq!((to.at, to.used), (now + 720, 100.0));
    assert_eq!(plot.segments.last().unwrap().last(), Some(&from));
    let short = view.demand_chart(cfg, now + 60, false, 1800, 240);
    assert_eq!(short.projection.unwrap().1.at, now + 240);
    assert!(
        view.demand_chart(cfg, now + 60, false, 300, 1800)
            .projection
            .is_none()
    );
    assert!(
        view.demand_chart(cfg, now + 900, false, 1800, 1800)
            .projection
            .is_none()
    );
    view.history[1].insert(0, sample(300, None));
    assert!(
        view.demand_chart(cfg, now + 60, false, 1800, 1800)
            .projection
            .is_none()
    );

    let preview = Quota {
        demand_lookback_minutes: 30,
        demand_horizon_minutes: 15,
        ..cfg
    };
    view.short_term = Some(window(60, now + 7200));
    view.history[1] = vec![sample(600, Some(window(55, now + 7200)))];
    let end = view
        .cycle_chart(preview, now + 60, false)
        .0
        .projection
        .unwrap()
        .1;
    assert_eq!((end.at, end.used), (now + 4800, 100.0));
    view.history[1][0].window = Some(window(59, now + 7200));
    let end = view
        .cycle_chart(preview, now + 60, false)
        .0
        .projection
        .unwrap()
        .1;
    assert_eq!((end.at, end.used), (now + 7200, 72.0));
}

#[test]
fn demand_chart_clips_both_windows_at_the_lookback_boundary() {
    let base = 1_800_000_000;
    let cfg = Quota {
        refresh_interval_seconds: 600,
        ..Quota::default()
    };
    let window = |used_percent| Window {
        used_percent: Some(used_percent),
        resets_at: Some(base + 7200),
        window_duration_mins: Some(10080),
    };
    let sample = |seconds, used_percent| forecast::Sample {
        first: base - seconds,
        last: base - seconds,
        window: Some(window(used_percent)),
    };

    for weekly in [false, true] {
        for update in [0, 1] {
            for constant in [false, true] {
                let used = if constant { 42 } else { 70 };
                let mut view = View {
                    captured_at: Some(base + update),
                    weekly: Some(window(used)),
                    short_term: Some(window(used)),
                    ..View::default()
                };
                let history = (1..=6)
                    .map(|n| sample(n * 600, if constant { 42 } else { (70 - n * 10) as u8 }))
                    .collect();
                view.history[usize::from(!weekly)] = history;

                let chart = view.demand_chart(cfg, base + update, weekly, 3600, 1800);
                let first = chart.segments.first().unwrap().first().unwrap();
                assert_eq!(first.at, base + update - 3600);
                let expected = if constant {
                    42.0
                } else {
                    10.0 + update as f64 / 60.0
                };
                assert!((first.used - expected).abs() < 1e-12);
                assert_eq!(
                    chart.segments.last().unwrap().last(),
                    Some(&forecast::ChartPoint {
                        at: base + update,
                        used: f64::from(used),
                    })
                );
                assert_eq!(chart.evidence, Evidence::Ready);
                let projection = chart.projection.expect("continuous history projects");
                assert_eq!(
                    projection.0,
                    *chart.segments.last().unwrap().last().unwrap()
                );
                assert_eq!(projection.1.at, base + update + 1800);
                let projected = if constant {
                    42.0
                } else if update == 0 {
                    100.0
                } else {
                    70.0 + (50.0 * 3600.0 / 3001.0) / 2.0
                };
                assert!((projection.1.used - projected).abs() < 1e-12);
            }
        }
    }
}

#[test]
fn demand_chart_clips_only_verified_continuous_intervals() {
    let now = 1_800_000_000;
    let cutoff = now - 3600;
    let cfg = Quota {
        refresh_interval_seconds: 1201,
        ..Quota::default()
    };
    let window = |used_percent, reset| Window {
        used_percent: Some(used_percent),
        resets_at: Some(reset),
        window_duration_mins: Some(300),
    };
    let current = window(40, now + 7200);
    let chart = |history: Vec<forecast::Sample>| {
        let mut view = View {
            captured_at: Some(now),
            short_term: Some(current),
            ..View::default()
        };
        view.history[1] = history;
        view.demand_chart(cfg, now, false, 3600, 1800)
    };
    let row = |first, last, value: Option<u8>, reset| forecast::Sample {
        first,
        last,
        window: value.map(|value| window(value, reset)),
    };

    let exact = chart(vec![row(cutoff, cutoff, Some(20), now + 7200)]);
    assert_eq!(
        exact
            .segments
            .iter()
            .flatten()
            .filter(|point| point.at == cutoff)
            .count(),
        1
    );

    let exact_with_older = chart(vec![
        row(cutoff, cutoff, Some(20), now + 7200),
        row(cutoff - 600, cutoff - 600, Some(10), now + 7200),
    ]);
    assert_eq!(
        exact_with_older
            .segments
            .iter()
            .flatten()
            .filter(|point| point.at == cutoff)
            .count(),
        1
    );
    assert!(
        exact_with_older
            .segments
            .iter()
            .flatten()
            .all(|point| point.at >= cutoff)
    );

    let aggregate = chart(vec![row(cutoff - 300, cutoff + 300, Some(20), now + 7200)]);
    assert_eq!(
        aggregate.segments[0].first(),
        Some(&forecast::ChartPoint {
            at: cutoff,
            used: 20.0,
        })
    );

    let aggregate_at_cutoff = chart(vec![
        row(cutoff, cutoff + 300, Some(20), now + 7200),
        row(cutoff - 600, cutoff - 300, Some(10), now + 7200),
    ]);
    assert_eq!(
        aggregate_at_cutoff
            .segments
            .iter()
            .flatten()
            .filter(|point| point.at == cutoff)
            .count(),
        1
    );
    assert!(
        aggregate_at_cutoff
            .segments
            .iter()
            .flatten()
            .all(|point| point.at >= cutoff)
    );

    let wide_aggregate = chart(vec![row(cutoff - 4000, cutoff + 300, Some(20), now + 7200)]);
    assert_eq!(wide_aggregate.segments[0].first().unwrap().at, cutoff + 300);

    let barriers = [
        row(cutoff - 1, cutoff - 1, None, now + 7200),
        row(cutoff - 1, cutoff - 1, Some(20), now + 7300),
        row(cutoff - 1, cutoff - 1, Some(50), now + 7200),
        row(cutoff, cutoff - 1, Some(20), now + 7200),
    ];
    for barrier in barriers {
        let blocked = chart(vec![barrier]);
        assert!(
            blocked
                .segments
                .iter()
                .flatten()
                .all(|point| point.at > cutoff)
        );
    }

    let mut view = View {
        captured_at: Some(now),
        short_term: Some(current),
        ..View::default()
    };
    let insufficient = view.demand_chart(cfg, now, false, 3600, 1800);
    assert_eq!(
        insufficient.segments,
        vec![vec![forecast::ChartPoint {
            at: now,
            used: 40.0
        }]]
    );
    assert_eq!(insufficient.evidence, Evidence::InsufficientHistory);
    assert!(insufficient.projection.is_none());

    view.history[1] = vec![row(cutoff - 10, cutoff - 10, Some(20), now + 7200)];
    let gap = view.demand_chart(
        Quota {
            refresh_interval_seconds: 600,
            ..Quota::default()
        },
        now,
        false,
        3600,
        1800,
    );
    assert!(gap.segments.iter().flatten().all(|point| point.at > cutoff));
}
