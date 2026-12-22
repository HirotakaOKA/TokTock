use crate::clock::{Zone, ceil_ms};
use crate::domain::{Provider, valid_model};
use anyhow::{Context, Result, ensure};
use jiff::{SignedDuration as Duration, Timestamp, ToSpan, civil::Date};
use rusqlite::Connection;
use serde::Serialize;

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
        };
        let end = match period {
            Period::Today => start.tomorrow(),
            Period::Week => start.checked_add(7.days()),
            Period::Month => start.checked_add(1.month()),
        }
        .context("calendar end out of range")?;
        Self::dates(start, end, tz)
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

pub fn timeseries(
    db: &Connection,
    range: Window,
    tz: &Zone,
    filter: &Filter,
    granularity: Granularity,
) -> Result<Vec<Bucket>> {
    timeseries_project(db, range, tz, filter, granularity, None)
}

pub(crate) fn timeseries_project(
    db: &Connection,
    range: Window,
    tz: &Zone,
    filter: &Filter,
    granularity: Granularity,
    project: Option<&str>,
) -> Result<Vec<Bucket>> {
    let params = bindings(range, filter)?;
    let mut series = Vec::new();
    let mut start = range.start;
    while start < range.end {
        ensure!(series.len() < 1500, "range exceeds 1500 buckets");
        let end = match granularity {
            Granularity::Hour => tz.next_hour(start)?,
            Granularity::Day => Window::calendar(start, tz, Period::Today)?.end,
            Granularity::Week => Window::calendar(start, tz, Period::Week)?.end,
            Granularity::Month => Window::calendar(start, tz, Period::Month)?.end,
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

    let predicate = if project.is_some() {
        " AND project_key=?6"
    } else {
        ""
    };
    let mut stmt = db.prepare_cached(&format!("SELECT time_ms, total {USAGE}{predicate}"))?;
    let mut rows = if let Some(key) = project {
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
