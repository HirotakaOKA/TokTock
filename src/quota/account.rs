//! Latest account aggregate, independent of local tokens and of quota windows.
use super::{Issue, Result, Status, protocol::Owner, store};
use crate::config::{Home, Quota};
use anyhow::ensure;
use jiff::{Timestamp, civil::Date};
use rusqlite::{Connection, OptionalExtension, TransactionBehavior, params};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

const STORE: &str = "data/codex-account-usage.sqlite";
const APP_ID: i64 = 0x54544155; // TTAU
pub(super) const METHOD: &str = "account/usage/read";

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
pub struct Summary {
    #[serde(alias = "lifetimeTokens")]
    pub lifetime_tokens: Option<u64>,
    #[serde(alias = "peakDailyTokens")]
    pub peak_daily_tokens: Option<u64>,
    #[serde(alias = "longestRunningTurnSec")]
    pub longest_running_turn_sec: Option<u64>,
    #[serde(alias = "currentStreakDays")]
    pub current_streak_days: Option<u64>,
    #[serde(alias = "longestStreakDays")]
    pub longest_streak_days: Option<u64>,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct Day {
    #[serde(alias = "startDate")]
    pub start_date: Date,
    pub tokens: Option<u64>,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct Usage {
    pub summary: Summary,
    #[serde(alias = "dailyUsageBuckets")]
    pub daily_usage_buckets: Option<Vec<Day>>,
}

impl Usage {
    pub(super) fn read(reply: Value) -> Result<Self> {
        let mut value: Self = serde_json::from_value(reply).map_err(|_| Issue::Protocol)?;
        if let Some(days) = &mut value.daily_usage_buckets {
            days.sort_unstable_by_key(|day| day.start_date);
            if days
                .windows(2)
                .any(|pair| pair[0].start_date == pair[1].start_date)
            {
                return Err(Issue::Protocol);
            }
        }
        Ok(value)
    }

    pub fn days(&self) -> &[Day] {
        self.daily_usage_buckets.as_deref().unwrap_or_default()
    }

    fn has_values(&self) -> bool {
        self.summary != Summary::default() || self.days().iter().any(|day| day.tokens.is_some())
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AccountView {
    pub usage: Option<Usage>,
    pub captured_at: Option<i64>,
    pub(super) issue: Option<Issue>,
}

impl AccountView {
    pub(super) fn missing(issue: Issue) -> Self {
        Self {
            issue: Some(issue),
            ..Self::default()
        }
    }

    pub fn status(&self, cfg: Quota, now: i64) -> Status {
        if !cfg.account_usage {
            Status::Unavailable
        } else if !self.usage.as_ref().is_some_and(Usage::has_values) {
            if self.issue.is_some_and(Issue::is_error) {
                Status::Error
            } else {
                Status::Unavailable
            }
        } else if self.issue.is_some()
            || self.captured_at.is_none_or(|at| {
                at > now || now.saturating_sub(at) >= 3 * cfg.refresh_interval_seconds as i64
            })
        {
            Status::Stale
        } else {
            Status::Available
        }
    }

    pub fn message(&self, cfg: Quota) -> Option<&'static str> {
        if !cfg.account_usage {
            return Some("Off. Enable Codex account usage in Settings.");
        }
        self.issue.map(|issue| match issue {
            Issue::Unavailable => "Codex did not provide account usage.",
            Issue::Unsupported => "Update Codex CLI for account usage support.",
            Issue::Network => "Cannot read Codex account usage. Check the connection.",
            Issue::Storage => "Cannot access the local account usage database.",
            _ => issue.message(),
        })
    }

    pub fn json(&self, cfg: Quota, now: Timestamp) -> Value {
        let usage = self.usage.as_ref().filter(|_| cfg.account_usage);
        let days = usage.map_or(&[][..], Usage::days);
        let summary = usage.map(|usage| usage.summary.clone()).unwrap_or_default();
        let status = self.status(cfg, now.as_second());
        json!({
            "source":"codex_app_server", "method":METHOD, "precision":"service_reported",
            "scope":"codex_account", "coverage":{"codex_cli":null,"codex_cloud":null,"chatgpt_chat":null},
            "status":status, "stale":status == Status::Stale,
            "captured_at": self.captured_at.filter(|_| cfg.account_usage)
                .and_then(|seconds| Timestamp::from_second(seconds).ok()),
            "as_of_utc":now, "message": self.message(cfg),
            "summary":summary, "daily_usage_buckets":usage.and_then(|v| v.daily_usage_buckets.as_ref()),
            "first_bucket_date":days.first().map(|b| b.start_date),
            "last_bucket_date":days.last().map(|b| b.start_date),
            "timezone":null, "period_start_utc":null, "period_end_utc":null,
            "data_quality":null, "last_scan_utc":null,
        })
    }
}

fn verify_db(db: &Connection) -> anyhow::Result<()> {
    let id: i64 = db.pragma_query_value(None, "application_id", |row| row.get(0))?;
    let version: i64 = db.pragma_query_value(None, "user_version", |row| row.get(0))?;
    ensure!(id == APP_ID && version == 1);
    Ok(())
}

pub(super) fn load(home: &Home, owner: &Owner) -> anyhow::Result<AccountView> {
    let file = store::local_database(home, STORE)?;
    if !file.try_exists()? {
        return Ok(AccountView::default());
    }
    let db = store::connect(&file, false)?;
    verify_db(&db)?;
    let saved = db
        .query_row(
            "SELECT captured_at, payload, failed FROM account_usage WHERE account_key=?1",
            [&owner.key],
            |row| {
                Ok((
                    row.get::<_, i64>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, bool>(2)?,
                ))
            },
        )
        .optional()?;
    let Some((captured, payload, failed)) = saved else {
        return Ok(AccountView::default());
    };
    Timestamp::from_second(captured)?;
    let usage = Usage::read(serde_json::from_str(&payload)?)
        .map_err(|_| anyhow::anyhow!("Invalid account usage cache"))?;
    Ok(AccountView {
        usage: Some(usage),
        captured_at: Some(captured),
        issue: failed.then_some(Issue::Network),
    })
}

pub(super) fn save(
    home: &Home,
    owner: &Owner,
    usage: Usage,
    now: i64,
    days: u16,
) -> anyhow::Result<AccountView> {
    let file = store::local_database(home, STORE)?;
    let mut db = store::connect(&file, true)?;
    let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let id: i64 = tx.pragma_query_value(None, "application_id", |row| row.get(0))?;
    let version: i64 = tx.pragma_query_value(None, "user_version", |row| row.get(0))?;
    if id == 0 && version == 0 {
        ensure!(
            !tx.prepare("SELECT 1 FROM sqlite_schema LIMIT 1")?
                .exists([])?
        );
        tx.pragma_update(None, "application_id", APP_ID)?;
        tx.execute_batch(
            "CREATE TABLE account_usage(
            account_key TEXT PRIMARY KEY CHECK(length(account_key)=64),
            source TEXT NOT NULL DEFAULT 'codex_app_server' CHECK(source='codex_app_server'),
            precision TEXT NOT NULL DEFAULT 'service_reported' CHECK(precision='service_reported'),
            scope TEXT NOT NULL DEFAULT 'codex_account' CHECK(scope='codex_account'),
            captured_at INTEGER NOT NULL,
            payload TEXT NOT NULL,
            failed INTEGER NOT NULL DEFAULT 0
        ) STRICT, WITHOUT ROWID;
        PRAGMA user_version=1;",
        )?;
    } else {
        verify_db(&tx)?;
    }
    tx.execute(
        "DELETE FROM account_usage WHERE captured_at < ?1",
        [now - i64::from(days) * 86400],
    )?;
    tx.execute(
        "INSERT INTO account_usage(account_key,captured_at,payload) VALUES(?1,?2,?3)
         ON CONFLICT(account_key) DO UPDATE SET captured_at=excluded.captured_at,
             payload=excluded.payload, failed=0",
        params![owner.key, now, serde_json::to_string(&usage)?],
    )?;
    tx.commit()?;
    Ok(AccountView {
        usage: Some(usage),
        captured_at: Some(now),
        issue: None,
    })
}

pub(super) fn failure(home: &Home, owner: &Owner) -> anyhow::Result<()> {
    let file = store::local_database(home, STORE)?;
    if file.try_exists()? {
        let db = store::connect(&file, true)?;
        verify_db(&db)?;
        db.execute(
            "UPDATE account_usage SET failed=1 WHERE account_key=?1 AND failed=0",
            [&owner.key],
        )?;
    }
    Ok(())
}
