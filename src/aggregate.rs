use crate::domain::{Provider, valid_model};
use anyhow::{Context, Result, ensure};
use chrono::{
    DateTime, Datelike, Days, Duration, Months, NaiveDate, Offset, TimeZone, Timelike, Utc,
};
use chrono_tz::{GapInfo, Tz};
use rusqlite::{Connection, Params};
use serde::Serialize;

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
pub struct Window {
    pub start: DateTime<Utc>,
    pub end: DateTime<Utc>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Period {
    Today,
    Week,
    Month,
}

impl Window {
    pub fn new(start: DateTime<Utc>, end: DateTime<Utc>) -> Result<Self> {
        ensure!(start < end, "start must precede end");
        ensure!(
            end - start <= Duration::days(3660),
            "range exceeds 3660 days"
        );
        Ok(Self { start, end })
    }

    pub fn calendar(now: DateTime<Utc>, tz: Tz, period: Period) -> Result<Self> {
        let day = now
            .naive_utc()
            .checked_add_offset(now.with_timezone(&tz).offset().fix())
            .context("local date out of range")?
            .date();
        let start = match period {
            Period::Today => Some(day),
            Period::Week => {
                day.checked_sub_days(Days::new(day.weekday().num_days_from_monday().into()))
            }
            Period::Month => day.with_day(1),
        }
        .context("calendar start out of range")?;
        let end = match period {
            Period::Today => start.succ_opt(),
            Period::Week => start.checked_add_days(Days::new(7)),
            Period::Month => start.checked_add_months(Months::new(1)),
        }
        .context("calendar end out of range")?;
        Self::dates(start, end, tz)
    }

    pub fn dates(from: NaiveDate, until_exclusive: NaiveDate, tz: Tz) -> Result<Self> {
        let midnight = |date: NaiveDate| {
            let local = date.and_time(chrono::NaiveTime::MIN);
            tz.from_local_datetime(&local)
                .earliest()
                .or_else(|| GapInfo::new(&local, &tz)?.end)
                .map(|dt| dt.to_utc())
                .context("local date has no valid start")
        };
        Self::new(midnight(from)?, midnight(until_exclusive)?)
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

fn ceil_ms(dt: DateTime<Utc>) -> i64 {
    dt.timestamp_millis() + i64::from(!dt.timestamp_subsec_nanos().is_multiple_of(1_000_000))
}

fn bindings(range: Window, filter: &Filter) -> Result<impl Params + '_> {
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
                count(*) FILTER (WHERE model='unknown')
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
    pub start: DateTime<Utc>,
    pub end: DateTime<Utc>,
    pub total: i64,
    pub events: i64,
}

fn hour_end(start: DateTime<Utc>, tz: Tz) -> Result<DateTime<Utc>> {
    let local = start.with_timezone(&tz);
    let elapsed = local.time().num_seconds_from_midnight() % 3600;
    let mut low = start.timestamp();
    let mut high = low + i64::from(3600 - elapsed);
    let instant = |ts| DateTime::from_timestamp(ts, 0).context("hour out of range");
    let offset = |ts| instant(ts).map(|dt| dt.with_timezone(&tz).offset().fix());
    if offset(high)? != local.offset().fix() {
        while high - low > 1 {
            let mid = low + (high - low) / 2;
            if offset(mid)? == local.offset().fix() {
                low = mid;
            } else {
                high = mid;
            }
        }
    }
    instant(high)
}

pub fn timeseries(
    db: &Connection,
    range: Window,
    tz: Tz,
    filter: &Filter,
    granularity: Granularity,
) -> Result<Vec<Bucket>> {
    let params = bindings(range, filter)?;
    let mut series = Vec::new();
    let mut start = range.start;
    while start < range.end {
        ensure!(series.len() < 1500, "range exceeds 1500 buckets");
        let end = match granularity {
            Granularity::Hour => hour_end(start, tz)?,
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

    let mut stmt = db.prepare_cached(&format!("SELECT time_ms, total {USAGE}"))?;
    let mut rows = stmt.query(params)?;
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
