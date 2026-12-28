use crate::clock::Zone;
use crate::{
    aggregate::{self, Filter, Group, Period, Row, Totals, Window},
    config::Config,
    domain::Provider,
    scan::{Status, status},
};
use anyhow::{Result, ensure};
use jiff::Timestamp;
use rusqlite::Connection;
use serde::Serialize;

#[derive(Debug, Clone, Serialize)]
pub struct Summary {
    pub as_of_utc: Timestamp,
    pub timezone: Zone,
    pub today: Totals,
    pub week: Totals,
    pub month: Totals,
    pub week_by_model: Vec<Row>,
    pub week_by_provider: Vec<Row>,
    pub collection: Status,
    pub stale: bool,
}

pub fn summary(db: &Connection, cfg: &Config, now: Timestamp, filter: &Filter) -> Result<Summary> {
    let tz = &cfg.general.timezone;
    let today = Window::calendar(now, tz, Period::Today)?;
    let week = Window::calendar(now, tz, Period::Week)?;
    let month = Window::calendar(now, tz, Period::Month)?;
    let mut summary = comparison(db, cfg, now, filter, [today, week, month])?;
    summary.week_by_model =
        aggregate::breakdown(db, week, filter, Group::Model, cfg.ui.max_models.max(2))?;
    summary.week_by_provider = aggregate::breakdown(db, week, filter, Group::Provider, 2)?;
    Ok(summary)
}

// The local dashboard shows separate rankings for its selected range.
pub(crate) fn comparison(
    db: &Connection,
    cfg: &Config,
    now: Timestamp,
    filter: &Filter,
    [today, week, month]: [Window; 3],
) -> Result<Summary> {
    let collection = status(db)?;
    Ok(Summary {
        as_of_utc: now,
        timezone: cfg.general.timezone.clone(),
        today: aggregate::totals(db, today, filter)?,
        week: aggregate::totals(db, week, filter)?,
        month: aggregate::totals(db, month, filter)?,
        week_by_model: Vec::new(),
        week_by_provider: Vec::new(),
        stale: collection.stale(Timestamp::now(), cfg.general.refresh_interval_seconds),
        collection,
    })
}

#[derive(Debug, Serialize)]
pub struct Session {
    pub session_key: String,
    pub provider: String,
    pub agent: String,
    pub parent_key: Option<String>,
    pub first_event_utc: Option<Timestamp>,
    pub last_event_utc: Option<Timestamp>,
    pub undated_events: i64,
    pub undated_tokens: i64,
    pub totals: Totals,
}

pub fn sessions(
    db: &Connection,
    key: Option<&str>,
    provider: Option<Provider>,
    limit: usize,
) -> Result<Vec<Session>> {
    ensure!(
        (1..=100).contains(&limit),
        "Choose a limit of 1 to 100 sessions."
    );
    if let Some(k) = key {
        ensure!(
            k.len() == 32
                && k.bytes()
                    .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase()),
            "Use a session key with 32 lowercase hexadecimal digits."
        );
    }
    let mut stmt=db.prepare_cached(
        "SELECT session_key,provider,
         CASE WHEN MIN(agent)=MAX(agent) THEN MIN(agent) ELSE 'unknown' END,
         CASE WHEN MIN(parent_key)=MAX(parent_key) THEN MIN(parent_key) END,
         MIN(time_ms),MAX(time_ms),COUNT(*) FILTER(WHERE time_ms IS NULL),
         COALESCE(SUM(total) FILTER(WHERE time_ms IS NULL),0),
         SUM(input_uncached),SUM(cache_read),SUM(cache_write),SUM(output),SUM(reasoning),SUM(total),COUNT(*),
         COUNT(*) FILTER(WHERE quality='confirmed'),COUNT(*) FILTER(WHERE quality='derived'),
         COUNT(*) FILTER(WHERE quality='partial'),COUNT(*) FILTER(WHERE quality='unknown'),
         COUNT(*) FILTER(WHERE model='unknown'),COUNT(*) FILTER(WHERE model_from_turn=1)
         FROM usage WHERE (?1 IS NULL OR session_key=?1) AND (?2 IS NULL OR provider=?2)
         AND session_key NOT IN (?4,?5)
         GROUP BY session_key,provider ORDER BY MAX(time_ms) DESC,session_key LIMIT ?3")?;
    let rows = stmt.query_map(
        (
            key,
            provider.map(Provider::name),
            limit,
            Provider::Codex.unknown_session(),
            Provider::ClaudeCode.unknown_session(),
        ),
        |row| {
            Ok(Session {
                session_key: row.get(0)?,
                provider: row.get(1)?,
                agent: row.get(2)?,
                parent_key: row.get(3)?,
                first_event_utc: row
                    .get::<_, Option<i64>>(4)?
                    .and_then(crate::clock::from_ms),
                last_event_utc: row
                    .get::<_, Option<i64>>(5)?
                    .and_then(crate::clock::from_ms),
                undated_events: row.get(6)?,
                undated_tokens: row.get(7)?,
                totals: Totals {
                    input_uncached: row.get(8)?,
                    cache_read: row.get(9)?,
                    cache_write: row.get(10)?,
                    output: row.get(11)?,
                    reasoning: row.get(12)?,
                    total: row.get(13)?,
                    events: row.get(14)?,
                    confirmed: row.get(15)?,
                    derived: row.get(16)?,
                    partial: row.get(17)?,
                    unknown: row.get(18)?,
                    unknown_model_events: row.get(19)?,
                    turn_model_events: row.get(20)?,
                },
            })
        },
    )?;
    Ok(rows.collect::<Result<Vec<_>, _>>()?)
}
