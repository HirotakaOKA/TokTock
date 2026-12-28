use jiff::{SignedDuration as Duration, Timestamp, civil::Date};
use rusqlite::{Connection, params};
use toktock::aggregate::*;
use toktock::clock::Zone;
use toktock::domain::{Provider, digest};

fn zone(name: &str) -> Zone {
    name.parse().unwrap()
}

fn utc(s: &str) -> Timestamp {
    s.parse().unwrap()
}

fn date(s: &str) -> Date {
    s.parse().unwrap()
}

fn window(start: &str, end: &str) -> Window {
    Window::new(utc(start), utc(end)).unwrap()
}

#[test]
fn tokyo_after_midnight_starts_a_new_day_week_and_month() {
    let now = utc("2023-12-31T15:00:00Z");
    for (period, end) in [
        (Period::Today, "2024-01-01T15:00:00Z"),
        (Period::Week, "2024-01-07T15:00:00Z"),
        (Period::Month, "2024-01-31T15:00:00Z"),
        (Period::Year, "2024-12-31T15:00:00Z"),
    ] {
        let range = Window::calendar(now, &zone("Asia/Tokyo"), period).unwrap();
        assert_eq!((range.start, range.end), (now, utc(end)));
    }
    let sunday = now - Duration::from_millis(1);
    let week = Window::calendar(sunday, &zone("Asia/Tokyo"), Period::Week).unwrap();
    assert_eq!(week.start, utc("2023-12-24T15:00:00Z"));
    assert_eq!(week.end, now);
}

#[test]
fn dates_handle_skipped_and_repeated_midnights() {
    for (tz, from, until, start, end) in [
        (
            zone("America/Toronto"),
            "1919-03-31",
            "1919-04-01",
            "1919-03-31T04:30:00Z",
            "1919-04-01T04:00:00Z",
        ),
        (
            zone("America/Sao_Paulo"),
            "2018-11-04",
            "2018-11-05",
            "2018-11-04T03:00:00Z",
            "2018-11-05T02:00:00Z",
        ),
        (
            zone("America/Havana"),
            "2023-11-05",
            "2023-11-06",
            "2023-11-05T04:00:00Z",
            "2023-11-06T05:00:00Z",
        ),
        (
            zone("Pacific/Apia"),
            "2011-12-30",
            "2012-01-01",
            "2011-12-30T10:00:00Z",
            "2011-12-31T10:00:00Z",
        ),
    ] {
        let range = Window::dates(date(from), date(until), &tz).unwrap();
        assert_eq!((range.start, range.end), (utc(start), utc(end)), "{tz}");
    }
}

#[test]
fn winter_boundaries_include_the_2026_canadian_zone_changes() {
    for (name, midnight) in [
        ("America/Winnipeg", "2026-12-01T05:00:00Z"),
        ("America/Edmonton", "2026-12-01T06:00:00Z"),
        ("America/Vancouver", "2026-12-01T07:00:00Z"),
    ] {
        let now = utc(midnight);
        let day = Window::calendar(now, &zone(name), Period::Today).unwrap();
        assert_eq!(day.start, now, "{name}");
        let previous =
            Window::calendar(now - Duration::from_millis(1), &zone(name), Period::Month).unwrap();
        assert_eq!(previous.end, now, "{name}");
    }
}

#[test]
fn configured_calendar_starts_restore_month_ends_and_leap_days() {
    let tz = zone("UTC");
    let month = CalendarStart::Month { day: 31, hour: 0 };
    let february = Window::calendar_start(utc("2023-02-15T12:00:00Z"), &tz, month).unwrap();
    assert_eq!(
        (february.start, february.end),
        (utc("2023-01-31T00:00:00Z"), utc("2023-02-28T00:00:00Z"))
    );
    let march = Window::calendar_start(utc("2023-03-15T12:00:00Z"), &tz, month).unwrap();
    assert_eq!(
        (march.start, march.end),
        (utc("2023-02-28T00:00:00Z"), utc("2023-03-31T00:00:00Z"))
    );

    let year = CalendarStart::Year {
        month: 2,
        day: 29,
        hour: 0,
    };
    let common = Window::calendar_start(utc("2023-03-01T12:00:00Z"), &tz, year).unwrap();
    assert_eq!(
        (common.start, common.end),
        (utc("2023-02-28T00:00:00Z"), utc("2024-02-29T00:00:00Z"))
    );
    let leap = Window::calendar_start(utc("2024-03-01T12:00:00Z"), &tz, year).unwrap();
    assert_eq!(
        (leap.start, leap.end),
        (utc("2024-02-29T00:00:00Z"), utc("2025-02-28T00:00:00Z"))
    );
}

#[test]
fn configured_day_starts_handle_gaps_repeats_and_fractional_offsets() {
    for (name, now, hour, start, end) in [
        (
            "America/New_York",
            "2024-03-10T12:00:00Z",
            2,
            "2024-03-10T07:00:00Z",
            "2024-03-11T06:00:00Z",
        ),
        (
            "America/New_York",
            "2024-11-03T12:00:00Z",
            1,
            "2024-11-03T05:00:00Z",
            "2024-11-04T06:00:00Z",
        ),
        (
            "Asia/Kathmandu",
            "2026-01-02T00:00:00Z",
            4,
            "2026-01-01T22:15:00Z",
            "2026-01-02T22:15:00Z",
        ),
    ] {
        let range =
            Window::calendar_start(utc(now), &zone(name), CalendarStart::Day { hour }).unwrap();
        assert_eq!((range.start, range.end), (utc(start), utc(end)), "{name}");
    }
}

#[test]
fn configured_boundaries_count_each_event_once() {
    let db = usage();
    add(&db, Some("2026-02-01T03:59:59.999Z"), "before", 13);
    add(&db, Some("2026-02-01T04:00:00Z"), "first", 7);
    add(&db, Some("2026-02-02T04:00:00Z"), "second", 11);
    let tz = zone("UTC");
    let start = CalendarStart::Day { hour: 4 };
    let first = Window::calendar_start(utc("2026-02-01T12:00:00Z"), &tz, start).unwrap();
    let second = Window::calendar_start(utc("2026-02-02T12:00:00Z"), &tz, start).unwrap();
    let first_total = totals(&db, first, &Filter::default()).unwrap();
    let second_total = totals(&db, second, &Filter::default()).unwrap();
    assert_eq!((first_total.total, first_total.events), (7, 1));
    assert_eq!((second_total.total, second_total.events), (11, 1));
}

#[test]
fn window_validation_rejects_inverted_empty_and_overlong_ranges() {
    let start = utc("2024-02-29T00:00:00Z");
    assert!(Window::new(start, start).is_err());
    assert!(Window::new(start, start - Duration::from_hours(1)).is_err());
    assert!(Window::new(start, start + Duration::from_hours(24 * 3660)).is_ok());
    assert!(
        Window::new(
            start,
            start + Duration::from_hours(24 * 3660) + Duration::from_millis(1)
        )
        .is_err()
    );
    assert!(Window::calendar(Timestamp::MAX, &zone("Asia/Tokyo"), Period::Week).is_err());
    assert!(Window::dates(Date::MIN, Date::MAX, &zone("UTC")).is_err());
}

fn usage() -> Connection {
    let db = Connection::open_in_memory().unwrap();
    db.execute_batch(
        "CREATE TABLE events (
            time_ms INTEGER, provider TEXT, model TEXT, session_key TEXT, quality TEXT,
            input_uncached INTEGER, cache_read INTEGER, cache_write INTEGER,
            output INTEGER, reasoning INTEGER, total INTEGER);
         CREATE VIEW usage AS SELECT *, 0 AS model_from_turn FROM events;",
    )
    .unwrap();
    db
}

fn add(db: &Connection, time: Option<&str>, model: &str, total: i64) {
    let time = time.map(|t| utc(t).as_millisecond());
    db.execute(
        "INSERT INTO events VALUES (?1, 'codex', ?2, ?3, 'confirmed', ?4, 0, 0, 0, 0, ?4)",
        params![time, model, digest(&["a"]), total],
    )
    .unwrap();
}

fn sample() -> (Connection, Window) {
    let db = usage();
    let start = "2024-02-29T00:00:00Z";
    let end = "2024-03-01T00:00:00Z";
    add(&db, Some(start), "alpha", 35);
    add(&db, Some("2024-02-29T23:59:59.999Z"), "beta", 15);
    add(&db, Some("2024-02-28T23:59:59.999Z"), "too-early", 100);
    add(&db, Some(end), "too-late", 200);
    add(&db, None, "undated", 300);
    db.execute(
        "INSERT INTO events VALUES
         (?1, 'codex', 'unknown', ?2, 'derived', 4, 6, 0, 5, 2, 15),
         (?1, 'claude_code', 'gamma', ?3, 'partial', 2, 0, 6, 2, 0, 10),
         (?1, 'claude_code', 'alpha', ?3, 'unknown', 6, 2, 7, 10, 0, 25)",
        params![utc(start).as_millisecond(), digest(&["b"]), digest(&["c"])],
    )
    .unwrap();
    db.execute_batch("PRAGMA query_only = ON").unwrap();
    (db, window(start, end))
}

#[test]
fn totals_exclude_missing_time_and_do_not_add_reasoning_twice() {
    let (db, range) = sample();
    let t = totals(&db, range, &Filter::default()).unwrap();
    assert_eq!((t.total, t.events), (100, 5));
    assert_eq!(
        (
            t.input_uncached,
            t.cache_read,
            t.cache_write,
            t.output,
            t.reasoning
        ),
        (62, 8, 13, 17, 2)
    );
    assert_eq!(
        (
            t.confirmed,
            t.derived,
            t.partial,
            t.unknown,
            t.unknown_model_events
        ),
        (2, 1, 1, 1, 1)
    );
    let narrower = Window::new(range.start + Duration::from_nanos(1), range.end).unwrap();
    assert_eq!(totals(&db, narrower, &Filter::default()).unwrap().total, 15);
    let wider = Window::new(range.start, range.end + Duration::from_nanos(1)).unwrap();
    assert_eq!(totals(&db, wider, &Filter::default()).unwrap().total, 300);
}

#[test]
fn shares_use_the_full_filtered_denominator_even_when_truncated() {
    let (db, range) = sample();
    let all = Filter::default();
    let rows = breakdown(&db, range, &all, Group::Model, 2).unwrap();
    let values: Vec<_> = rows
        .iter()
        .map(|r| (r.name.as_str(), r.total, r.share, r.is_other))
        .collect();
    assert_eq!(
        values,
        [
            ("alpha", 60, 0.6, false),
            ("beta", 15, 0.15, false),
            ("Other", 25, 0.25, true)
        ]
    );
    let rows = breakdown(&db, range, &all, Group::Provider, 100).unwrap();
    assert_eq!(rows.len(), 2);
    assert_eq!((rows[0].name.as_str(), rows[0].share), ("codex", 0.65));
    assert_eq!(
        (rows[1].name.as_str(), rows[1].share),
        ("claude_code", 0.35)
    );

    let mut filter = Filter {
        provider: Some(Provider::Codex),
        ..all
    };
    let rows = breakdown(&db, range, &filter, Group::Model, 3).unwrap();
    assert_eq!(rows.len(), 3);
    assert_eq!(
        (rows[2].name.as_str(), rows[2].share),
        ("unknown", 15.0 / 65.0)
    );
    filter.session_key = Some(digest(&["a"]));
    assert_eq!(totals(&db, range, &filter).unwrap().total, 50);
    filter.model = Some("alpha".into());
    assert_eq!(totals(&db, range, &filter).unwrap().total, 35);
    let rows = breakdown(&db, range, &filter, Group::Model, 1).unwrap();
    assert_eq!((rows.len(), rows[0].share), (1, 1.0));
    filter.provider = Some(Provider::ClaudeCode);
    assert_eq!(totals(&db, range, &filter).unwrap().events, 0);
    assert!(
        breakdown(&db, range, &filter, Group::Model, 1)
            .unwrap()
            .is_empty()
    );
}

#[test]
fn zero_totals_and_an_actual_model_named_other_are_unambiguous() {
    let db = usage();
    let start = "2024-01-01T00:00:00Z";
    let range = window(start, "2024-01-02T00:00:00Z");
    let f = Filter::default();
    let empty = totals(&db, range, &f).unwrap();
    assert_eq!((empty.total, empty.events, empty.confirmed), (0, 0, 0));
    add(&db, Some(start), "Other", 0);
    add(&db, Some(start), "z", 0);
    let rows = breakdown(&db, range, &f, Group::Model, 1).unwrap();
    assert_eq!(rows.len(), 2);
    assert_eq!((rows[0].name.as_str(), rows[0].is_other), ("Other", false));
    assert!(rows[1].is_other);
    assert!(rows.iter().all(|r| r.share == 0.0));
}

#[test]
fn invalid_filters_ranges_limits_and_overflow_fail_closed() {
    let (db, range) = sample();
    let f = Filter::default();
    assert!(breakdown(&db, range, &f, Group::Model, 0).is_err());
    assert!(breakdown(&db, range, &f, Group::Model, 101).is_err());
    let invalid = Window {
        start: range.end,
        end: range.start,
    };
    assert!(totals(&db, invalid, &f).is_err());
    let model = Filter {
        model: Some("a' OR 1=1".into()),
        ..Filter::default()
    };
    let key = Filter {
        session_key: Some("abc".into()),
        ..Filter::default()
    };
    assert!(totals(&db, range, &model).is_err());
    assert!(breakdown(&db, range, &key, Group::Model, 1).is_err());
    let db = usage();
    for name in ["a", "b"] {
        add(&db, Some("2024-02-29T12:34:56Z"), name, i64::MAX);
    }
    assert!(totals(&db, range, &f).is_err());
    assert!(breakdown(&db, range, &f, Group::Model, 1).is_err());
}

#[test]
fn hourly_buckets_separate_both_fall_hours_and_skip_the_spring_gap() {
    let db = usage();
    let tz = zone("America/New_York");
    let f = Filter::default();
    let spring = Window::dates(date("2024-03-10"), date("2024-03-11"), &tz).unwrap();
    let fall = Window::dates(date("2024-11-03"), date("2024-11-04"), &tz).unwrap();
    for (time, n) in [
        ("2024-11-03T05:59:59.999Z", 2),
        ("2024-11-03T06:00:00Z", 3),
        ("2024-11-03T07:00:00Z", 4),
    ] {
        add(&db, Some(time), "a", n);
    }
    let series = timeseries(&db, spring, &tz, &f, Granularity::Hour).unwrap();
    assert_eq!(series.len(), 23);
    assert_eq!(series[2].start, utc("2024-03-10T07:00:00Z"));
    assert!(series.iter().all(|b| b.events == 0 && b.total == 0));
    let series = timeseries(&db, fall, &tz, &f, Granularity::Hour).unwrap();
    assert_eq!(series.len(), 25);
    assert_eq!(
        (series[1].total, series[2].total, series[3].total),
        (2, 3, 4)
    );
    assert_eq!(series[1].start, utc("2024-11-03T05:00:00Z"));
    assert_eq!(series[2].start, utc("2024-11-03T06:00:00Z"));
    assert_eq!(series.iter().map(|b| b.events).sum::<i64>(), 3);
}

#[test]
fn hours_follow_fractional_offsets_and_non_hour_dst_changes() {
    for (tz, start, boundary, end) in [
        (
            zone("Asia/Kolkata"),
            "2024-03-01T00:15:00Z",
            "2024-03-01T00:30:00Z",
            "2024-03-01T00:50:00Z",
        ),
        (
            zone("Asia/Kathmandu"),
            "2024-03-01T00:00:00Z",
            "2024-03-01T00:15:00Z",
            "2024-03-01T00:22:00Z",
        ),
        (
            zone("Pacific/Chatham"),
            "2024-09-28T13:45:00Z",
            "2024-09-28T14:00:00Z",
            "2024-09-28T14:10:00Z",
        ),
        (
            zone("Australia/Lord_Howe"),
            "2024-10-05T15:30:00Z",
            "2024-10-05T16:00:00Z",
            "2024-10-05T16:30:00Z",
        ),
    ] {
        let range = window(start, end);
        let series =
            timeseries(&usage(), range, &tz, &Filter::default(), Granularity::Hour).unwrap();
        assert_eq!(series.len(), 2);
        assert_eq!(
            (series[0].start, series[0].end),
            (range.start, utc(boundary))
        );
        assert_eq!((series[1].start, series[1].end), (utc(boundary), range.end));
    }
}

#[test]
fn calendar_buckets_clip_a_partial_first_and_last_period() {
    let db = usage();
    let range = window("2024-02-28T19:45:30Z", "2024-03-12T22:00:00Z");
    let f = Filter {
        model: Some("match".into()),
        ..Filter::default()
    };
    let tz = zone("America/New_York");
    add(&db, Some("2024-02-28T19:45:30Z"), "match", 7);
    add(&db, Some("2024-03-01T05:00:00Z"), "match", 4);
    add(&db, Some("2024-03-11T04:00:00Z"), "match", 2);
    add(&db, Some("2024-03-11T04:00:00Z"), "discard", 50);
    add(&db, Some("2024-03-12T22:00:00Z"), "match", 100);
    for (granularity, expected) in [
        (Granularity::Day, 14),
        (Granularity::Week, 3),
        (Granularity::Month, 2),
    ] {
        let series = timeseries(&db, range, &tz, &f, granularity).unwrap();
        assert_eq!(series.len(), expected);
        assert_eq!(series[0].start, range.start);
        assert_eq!(series.last().unwrap().end, range.end);
        assert!(series.windows(2).all(|w| w[0].end == w[1].start));
        assert_eq!(series.iter().map(|b| b.total).sum::<i64>(), 13);
        assert_eq!(series.iter().map(|b| b.events).sum::<i64>(), 3);
        match granularity {
            Granularity::Week => {
                assert_eq!(series[1].start, utc("2024-03-04T05:00:00Z"));
                assert_eq!(series[2].start, utc("2024-03-11T04:00:00Z"));
                assert_eq!(
                    (series[0].total, series[1].total, series[2].total),
                    (11, 0, 2)
                );
            }
            Granularity::Month => {
                assert_eq!(series[1].start, utc("2024-03-01T05:00:00Z"));
                assert_eq!((series[0].total, series[1].total), (7, 6));
            }
            Granularity::Day => assert_eq!(
                series[11].end.duration_since(series[11].start),
                Duration::from_hours(23)
            ),
            Granularity::Hour => unreachable!(),
        }
    }
}

#[test]
fn series_reject_excess_buckets_and_integer_overflow() {
    let db = usage();
    let start = utc("2024-03-01T00:00:00Z");
    let f = Filter::default();
    let range = Window::new(start, start + Duration::from_hours(1500)).unwrap();
    assert_eq!(
        timeseries(&db, range, &zone("UTC"), &f, Granularity::Hour)
            .unwrap()
            .len(),
        1500
    );
    assert!(timeseries(&db, range, &zone("Asia/Kolkata"), &f, Granularity::Hour).is_err());
    let range = Window::new(start, start + Duration::from_hours(24 * 1501)).unwrap();
    assert!(timeseries(&db, range, &zone("UTC"), &f, Granularity::Day).is_err());
    for _ in 0..2 {
        add(&db, Some("2024-03-01T01:23:45Z"), "a", i64::MAX);
    }
    assert!(timeseries(&db, range, &zone("UTC"), &f, Granularity::Week).is_err());
}

#[test]
fn one_hundred_named_groups_leave_one_summary_row_for_the_rest() {
    let db = usage();
    let start = "2024-01-01T00:00:00Z";
    for n in (1..=120).rev() {
        add(&db, Some(start), &format!("model-{n:03}"), 1);
    }
    let range = window(start, "2024-01-02T00:00:00Z");
    let rows = breakdown(&db, range, &Filter::default(), Group::Model, 100).unwrap();
    assert_eq!(rows.len(), 101);
    assert_eq!(rows[0].name, "model-001");
    assert_eq!(rows[99].name, "model-100");
    assert!(rows[100].is_other);
    assert_eq!((rows[100].total, rows[100].share), (20, 1.0 / 6.0));
}
