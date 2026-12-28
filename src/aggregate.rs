use crate::clock::{Zone, ceil_ms};
use crate::domain::{Provider, valid_model};
use anyhow::{Context, Result, ensure};
use jiff::{SignedDuration as Duration, Timestamp, ToSpan, civil::Date};
use rusqlite::Connection;
use serde::Serialize;
use std::collections::HashMap;

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
pub struct Window {
    pub start: Timestamp,
    pub end: Timestamp,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Period {
    Today,
    Week,
    Month,
    Year,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CalendarStart {
    Day { hour: u8 },
    Week { weekday: u8, hour: u8 },
    Month { day: u8, hour: u8 },
    Year { month: u8, day: u8, hour: u8 },
}

fn clamped_date(month: Date, day: u8) -> Result<Date> {
    (1..=day)
        .rev()
        .find_map(|day| Date::new(month.year(), month.month(), day as i8).ok())
        .context("invalid calendar start")
}

impl Window {
    pub fn new(start: Timestamp, end: Timestamp) -> Result<Self> {
        ensure!(start < end, "start must precede end");
        ensure!(
            end.duration_since(start) <= Duration::from_hours(24 * 3660),
            "range exceeds 3660 days"
        );
        Ok(Self { start, end })
    }

    pub fn calendar(now: Timestamp, tz: &Zone, period: Period) -> Result<Self> {
        let day = tz.local(now).date();
        let start = match period {
            Period::Today => day,
            Period::Week => {
                day.checked_sub(i64::from(day.weekday().to_monday_zero_offset()).days())?
            }
            Period::Month => day.first_of_month(),
            Period::Year => Date::new(day.year(), 1, 1)?,
        };
        let end = match period {
            Period::Today => start.tomorrow(),
            Period::Week => start.checked_add(7.days()),
            Period::Month => start.checked_add(1.month()),
            Period::Year => start.checked_add(12.months()),
        }
        .context("calendar end out of range")?;
        Self::dates(start, end, tz)
    }

    pub fn calendar_start(now: Timestamp, tz: &Zone, start: CalendarStart) -> Result<Self> {
        let today = tz.local(now).date();
        let hour = match start {
            CalendarStart::Day { hour }
            | CalendarStart::Week { hour, .. }
            | CalendarStart::Month { hour, .. }
            | CalendarStart::Year { hour, .. } => hour,
        };
        ensure!(hour <= 23, "invalid calendar start hour");
        let (start, end) = match start {
            CalendarStart::Day { .. } => {
                let mut start = today;
                if tz.start_at(start, hour)? > now {
                    start = start.yesterday()?;
                }
                (start, start.tomorrow()?)
            }
            CalendarStart::Week { weekday, .. } => {
                ensure!(weekday <= 6, "invalid calendar start weekday");
                let current = i64::from(today.weekday().to_monday_zero_offset());
                let distance = (current - i64::from(weekday)).rem_euclid(7);
                let mut start = today.checked_sub(distance.days())?;
                if tz.start_at(start, hour)? > now {
                    start = start.checked_sub(7.days())?;
                }
                (start, start.checked_add(7.days())?)
            }
            CalendarStart::Month { day, .. } => {
                ensure!((1..=31).contains(&day), "invalid calendar start day");
                let mut month = today.first_of_month();
                if tz.start_at(clamped_date(month, day)?, hour)? > now {
                    month = month.checked_sub(1.month())?;
                }
                (
                    clamped_date(month, day)?,
                    clamped_date(month.checked_add(1.month())?, day)?,
                )
            }
            CalendarStart::Year { month, day, .. } => {
                ensure!(
                    Date::new(2000, month as i8, day as i8).is_ok(),
                    "invalid calendar year start"
                );
                let configured = |year: Date| -> Result<Date> {
                    clamped_date(year.checked_add((i64::from(month) - 1).months())?, day)
                };
                let mut year = Date::new(today.year(), 1, 1)?;
                if tz.start_at(configured(year)?, hour)? > now {
                    year = year.checked_sub(12.months())?;
                }
                (
                    configured(year)?,
                    configured(year.checked_add(12.months())?)?,
                )
            }
        };
        Self::new(tz.start_at(start, hour)?, tz.start_at(end, hour)?)
    }

    pub fn dates(from: Date, until_exclusive: Date, tz: &Zone) -> Result<Self> {
        Self::new(tz.start_of_day(from)?, tz.start_of_day(until_exclusive)?)
    }
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct Filter {
    pub provider: Option<Provider>,
    pub model: Option<String>,
    pub session_key: Option<String>,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize)]
pub struct Totals {
    pub input_uncached: i64,
    pub cache_read: i64,
    pub cache_write: i64,
    pub output: i64,
    pub reasoning: i64,
    pub total: i64,
    pub events: i64,
    pub confirmed: i64,
    pub derived: i64,
    pub partial: i64,
    pub unknown: i64,
    pub unknown_model_events: i64,
    pub turn_model_events: i64,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Group {
    Model,
    Provider,
    Agent,
    Project,
}

#[derive(Clone, Debug, Serialize)]
pub struct Row {
    pub name: String,
    pub total: i64,
    pub share: f64,
    pub is_other: bool,
}

const USAGE: &str = "FROM usage WHERE time_ms >= ?1 AND time_ms < ?2
                    AND (?3 IS NULL OR provider = ?3)
                    AND (?4 IS NULL OR model = ?4)
                    AND (?5 IS NULL OR session_key = ?5)";

type UsageBindings<'a> = (
    i64,
    i64,
    Option<&'static str>,
    Option<&'a str>,
    Option<&'a str>,
);

fn bindings(range: Window, filter: &Filter) -> Result<UsageBindings<'_>> {
    Window::new(range.start, range.end)?;
    if let Some(model) = &filter.model {
        ensure!(valid_model(model), "invalid model");
    }
    if let Some(key) = &filter.session_key {
        ensure!(
            key.len() == 32
                && key
                    .bytes()
                    .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase()),
            "invalid session key"
        );
    }
    Ok((
        ceil_ms(range.start),
        ceil_ms(range.end),
        filter.provider.map(Provider::name),
        filter.model.as_deref(),
        filter.session_key.as_deref(),
    ))
}

pub fn totals(db: &Connection, range: Window, filter: &Filter) -> Result<Totals> {
    let params = bindings(range, filter)?;
    let sql = format!(
        "SELECT coalesce(sum(input_uncached),0), coalesce(sum(cache_read),0),
                coalesce(sum(cache_write),0), coalesce(sum(output),0),
                coalesce(sum(reasoning),0), coalesce(sum(total),0), count(*),
                count(*) FILTER (WHERE quality='confirmed'),
                count(*) FILTER (WHERE quality='derived'),
                count(*) FILTER (WHERE quality='partial'),
                count(*) FILTER (WHERE quality='unknown'),
                count(*) FILTER (WHERE model='unknown'),
                count(*) FILTER (WHERE model_from_turn=1)
         {USAGE}"
    );
    Ok(db.prepare_cached(&sql)?.query_row(params, |r| {
        Ok(Totals {
            input_uncached: r.get(0)?,
            cache_read: r.get(1)?,
            cache_write: r.get(2)?,
            output: r.get(3)?,
            reasoning: r.get(4)?,
            total: r.get(5)?,
            events: r.get(6)?,
            confirmed: r.get(7)?,
            derived: r.get(8)?,
            partial: r.get(9)?,
            unknown: r.get(10)?,
            unknown_model_events: r.get(11)?,
            turn_model_events: r.get(12)?,
        })
    })?)
}

pub fn breakdown(
    db: &Connection,
    range: Window,
    filter: &Filter,
    group: Group,
    limit: usize,
) -> Result<Vec<Row>> {
    ensure!((1..=100).contains(&limit), "limit must be 1 to 100");
    let params = bindings(range, filter)?;
    let column = match group {
        Group::Model => "model",
        Group::Provider => "provider",
        Group::Agent => "agent",
        Group::Project => "COALESCE(project_key,'unknown')",
    };
    let sql = format!("SELECT {column}, sum(total) {USAGE} GROUP BY 1 ORDER BY 2 DESC, 1");
    let mut stmt = db.prepare_cached(&sql)?;
    let mut groups = stmt.query(params)?;
    let mut denominator = 0_i64;
    let mut result: Vec<Row> = Vec::new();
    while let Some(r) = groups.next()? {
        let total: i64 = r.get(1)?;
        denominator = denominator
            .checked_add(total)
            .context("token sum overflow")?;
        if result.len() > limit {
            result[limit].total += total;
        } else {
            let is_other = result.len() == limit;
            let name = if is_other { "Other".into() } else { r.get(0)? };
            result.push(Row {
                name,
                total,
                share: 0.0,
                is_other,
            });
        }
    }
    if denominator > 0 {
        for row in &mut result {
            row.share = row.total as f64 / denominator as f64;
        }
    }
    Ok(result)
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Granularity {
    Hour,
    Day,
    Week,
    Month,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
pub struct Bucket {
    pub start: Timestamp,
    pub end: Timestamp,
    pub total: i64,
    pub events: i64,
}

pub(crate) struct ModelData {
    pub rows: Vec<Row>,
    pub buckets: Vec<Vec<i64>>,
}

pub(crate) fn model_timeseries(
    db: &Connection,
    range: Window,
    filter: &Filter,
    buckets: &[Bucket],
    limit: usize,
) -> Result<ModelData> {
    ensure!(buckets.len() <= 1500, "range exceeds 1500 buckets");
    // The ranking can have more rows than the chart. Keep only the 16 named
    // layer indices, with a distinct final column for all remaining models.
    let result = breakdown(db, range, filter, Group::Model, limit)?;
    let columns: HashMap<_, _> = result
        .iter()
        .take(16)
        .take_while(|row| !row.is_other)
        .enumerate()
        .map(|(index, row)| (row.name.as_str(), index))
        .collect();
    let width = columns.len() + usize::from(columns.len() < result.len());
    let mut series = vec![vec![0_i64; width]; buckets.len()];
    let mut stmt = db.prepare_cached(&format!("SELECT time_ms, model, total {USAGE}"))?;
    let mut rows = stmt.query(bindings(range, filter)?)?;
    while let Some(row) = rows.next()? {
        let time: i64 = row.get(0)?;
        let model = row.get_ref(1)?.as_str()?;
        let bucket = buckets.partition_point(|bucket| ceil_ms(bucket.end) <= time);
        let layer = columns.get(model).copied().unwrap_or(columns.len());
        let value = series
            .get_mut(bucket)
            .and_then(|values| values.get_mut(layer))
            .context("usage event outside model series")?;
        *value = value
            .checked_add(row.get(2)?)
            .context("token sum overflow")?;
    }
    for (bucket, values) in buckets.iter().zip(&series) {
        let total = values.iter().try_fold(0_i64, |sum, value| {
            sum.checked_add(*value).context("token sum overflow")
        })?;
        ensure!(
            total == bucket.total,
            "model series does not match token total"
        );
    }
    Ok(ModelData {
        rows: result,
        buckets: series,
    })
}

pub fn timeseries(
    db: &Connection,
    range: Window,
    tz: &Zone,
    filter: &Filter,
    granularity: Granularity,
) -> Result<Vec<Bucket>> {
    timeseries_buckets(db, range, tz, filter, granularity, BucketOptions::default())
}

pub(crate) fn timeseries_24h(
    db: &Connection,
    range: Window,
    tz: &Zone,
    filter: &Filter,
) -> Result<Vec<Bucket>> {
    timeseries_buckets(
        db,
        range,
        tz,
        filter,
        Granularity::Hour,
        BucketOptions {
            fixed_hours: true,
            ..BucketOptions::default()
        },
    )
}

pub(crate) fn timeseries_aligned(
    db: &Connection,
    range: Window,
    tz: &Zone,
    filter: &Filter,
    granularity: Granularity,
    origin: CalendarStart,
) -> Result<Vec<Bucket>> {
    timeseries_buckets(
        db,
        range,
        tz,
        filter,
        granularity,
        BucketOptions {
            origin: Some(origin),
            ..BucketOptions::default()
        },
    )
}

pub(crate) fn timeseries_project(
    db: &Connection,
    range: Window,
    tz: &Zone,
    filter: &Filter,
    granularity: Granularity,
    project: Option<&str>,
) -> Result<Vec<Bucket>> {
    timeseries_buckets(
        db,
        range,
        tz,
        filter,
        granularity,
        BucketOptions {
            project,
            ..BucketOptions::default()
        },
    )
}

#[derive(Default)]
struct BucketOptions<'a> {
    origin: Option<CalendarStart>,
    project: Option<&'a str>,
    fixed_hours: bool,
}

fn timeseries_buckets(
    db: &Connection,
    range: Window,
    tz: &Zone,
    filter: &Filter,
    granularity: Granularity,
    options: BucketOptions<'_>,
) -> Result<Vec<Bucket>> {
    let params = bindings(range, filter)?;
    let mut series = Vec::new();
    let mut start = range.start;
    while start < range.end {
        ensure!(series.len() < 1500, "range exceeds 1500 buckets");
        let end = if let Some(origin) = options.origin {
            Window::calendar_start(start, tz, origin)?.end
        } else if options.fixed_hours {
            start
                .checked_add(Duration::from_hours(1))
                .context("hour out of range")?
        } else {
            match granularity {
                Granularity::Hour => tz.next_hour(start)?,
                Granularity::Day => Window::calendar(start, tz, Period::Today)?.end,
                Granularity::Week => Window::calendar(start, tz, Period::Week)?.end,
                Granularity::Month => Window::calendar(start, tz, Period::Month)?.end,
            }
        }
        .min(range.end);
        ensure!(end > start, "invalid calendar interval");
        series.push(Bucket {
            start,
            end,
            total: 0,
            events: 0,
        });
        start = end;
    }

    let predicate = if options.project.is_some() {
        " AND project_key=?6"
    } else {
        ""
    };
    let mut stmt = db.prepare_cached(&format!("SELECT time_ms, total {USAGE}{predicate}"))?;
    let mut rows = if let Some(key) = options.project {
        let (from, to, provider, model, session) = params;
        stmt.query((from, to, provider, model, session, key))?
    } else {
        stmt.query(params)?
    };
    while let Some(row) = rows.next()? {
        let time: i64 = row.get(0)?;
        let i = series.partition_point(|b| ceil_ms(b.end) <= time);
        let bucket = &mut series[i];
        bucket.total = bucket
            .total
            .checked_add(row.get(1)?)
            .context("token sum overflow")?;
        bucket.events += 1;
    }
    Ok(series)
}

#[cfg(test)]
mod model_tests {
    use super::*;
    use crate::domain::digest;
    use rusqlite::params;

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

    fn add(db: &Connection, time: &str, model: &str, total: i64) {
        db.execute(
            "INSERT INTO events VALUES (?1, 'codex', ?2, ?3, 'confirmed', ?4, 0, 0, 0, 0, ?4)",
            params![
                time.parse::<Timestamp>().unwrap().as_millisecond(),
                model,
                digest(&[model]),
                total
            ],
        )
        .unwrap();
    }

    #[test]
    fn model_rows_keep_name_ties_zero_unknown_and_other_across_bucket_counts() {
        let range = Window::new(
            "2024-01-01T00:00:00Z".parse().unwrap(),
            "2024-01-03T00:00:00Z".parse().unwrap(),
        )
        .unwrap();
        for count in [0, 1, 3, 5, 8, 9, 15, 16, 17, 50] {
            let db = usage();
            let names: Vec<_> = (0..count)
                .map(|index| match index {
                    0 => "Other".to_owned(),
                    1 => "unknown".to_owned(),
                    _ => format!("model-{index:02}"),
                })
                .collect();
            for (index, name) in names.iter().enumerate() {
                let total = if index == 2 { 0 } else { 5 };
                add(&db, "2024-01-01T01:00:00Z", name, total);
                add(&db, "2024-01-02T01:00:00Z", name, total);
            }
            let tz = "UTC".parse().unwrap();
            let buckets =
                timeseries(&db, range, &tz, &Filter::default(), Granularity::Day).unwrap();
            let data = model_timeseries(&db, range, &Filter::default(), &buckets, 16).unwrap();
            let mut expected = names.clone();
            expected.sort_by(|left, right| {
                let left_total = if left == "model-02" { 0 } else { 10 };
                let right_total = if right == "model-02" { 0 } else { 10 };
                right_total.cmp(&left_total).then_with(|| left.cmp(right))
            });
            let named = expected.len().min(16);
            expected.truncate(named);
            assert_eq!(
                data.rows
                    .iter()
                    .take(named)
                    .map(|row| row.name.as_str())
                    .collect::<Vec<_>>(),
                expected.iter().map(String::as_str).collect::<Vec<_>>(),
                "ranking for {count} models"
            );
            assert_eq!(data.rows.len(), named + usize::from(count > 16));
            assert_eq!(data.buckets.len(), 2);
            let expected_total = (count - usize::from(count >= 3)) as i64 * 10;
            for (index, row) in data.rows.iter().enumerate() {
                let total = if index == 16 {
                    expected_total - 160
                } else if expected[index] == "model-02" {
                    0
                } else {
                    10
                };
                assert_eq!(row.is_other, index == 16);
                assert_eq!(row.total, total);
                assert_eq!(row.share, total as f64 / expected_total as f64);
                assert_eq!(data.buckets[0][index], total / 2);
                assert_eq!(data.buckets[1][index], total / 2);
            }
            let total_per_day = (count - usize::from(count >= 3)) as i64 * 5;
            assert_eq!(data.buckets[0].iter().sum::<i64>(), total_per_day);
            assert_eq!(data.buckets[1].iter().sum::<i64>(), total_per_day);
            if count > 16 {
                let other = data.rows.last().unwrap();
                assert_eq!((other.name.as_str(), other.is_other), ("Other", true));
                assert_eq!(
                    other.total,
                    (count - 16 - usize::from(count > 2)) as i64 * 10
                );
            }
            if count > 0 {
                let actual = data.rows.iter().find(|row| row.name == "Other").unwrap();
                assert!(!actual.is_other, "the real Other row is retained");
            }
        }
    }

    #[test]
    fn dense_layers_are_bounded_independently_of_model_count_and_breakdown_limit() {
        let db = usage();
        let start: Timestamp = "2024-01-01T00:00:00Z".parse().unwrap();
        let tz = "UTC".parse().unwrap();
        let range = Window::new(start, start.checked_add(1500.hours()).unwrap()).unwrap();
        for index in 0..100 {
            add(&db, "2024-01-01T01:00:00Z", &format!("m{index:02}"), 2);
        }
        add(&db, "2024-03-03T11:00:00Z", "m99", 1);
        let filter = Filter::default();
        let buckets = timeseries(&db, range, &tz, &filter, Granularity::Hour).unwrap();
        assert_eq!(buckets.len(), 1500);
        let data = model_timeseries(&db, range, &filter, &buckets, 50).unwrap();
        assert_eq!(data.rows.len(), 51);
        assert_eq!(data.rows[0].name, "m99");
        assert_eq!(data.rows[50].total, 100);
        assert!(data.buckets.iter().all(|bucket| bucket.len() == 17));
        assert_eq!(data.buckets[1][16], 168);
        assert_eq!(data.buckets[1499][0], 1);
        let mut excess = buckets.clone();
        excess.push(buckets[1499]);
        assert!(model_timeseries(&db, range, &filter, &excess, 50).is_err());
        let too_long = Window::new(start, start.checked_add(1501.hours()).unwrap()).unwrap();
        assert!(timeseries(&db, too_long, &tz, &filter, Granularity::Hour).is_err());
    }

    #[test]
    fn model_timeseries_rejects_model_and_total_overflow() {
        let range = Window::new(
            "2024-01-01T00:00:00Z".parse().unwrap(),
            "2024-01-03T00:00:00Z".parse().unwrap(),
        )
        .unwrap();
        let tz = "UTC".parse().unwrap();
        let db = usage();
        add(&db, "2024-01-01T01:00:00Z", "same-model", i64::MAX);
        add(&db, "2024-01-02T01:00:00Z", "same-model", 1);
        let buckets = timeseries(&db, range, &tz, &Filter::default(), Granularity::Day).unwrap();
        assert!(model_timeseries(&db, range, &Filter::default(), &buckets, 16).is_err());

        let db = usage();
        add(&db, "2024-01-01T01:00:00Z", "model-a", i64::MAX);
        add(&db, "2024-01-02T01:00:00Z", "model-b", 1);
        let buckets = timeseries(&db, range, &tz, &Filter::default(), Granularity::Day).unwrap();
        assert!(model_timeseries(&db, range, &Filter::default(), &buckets, 16).is_err());
    }
}
