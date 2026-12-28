//! Quota history has a separate lifecycle from the rebuildable token index.
use super::{
    Issue, View, Window, adaptive,
    forecast::{MAX_HISTORY_SECONDS, PROFILE_ROWS, Sample},
    protocol::{Bucket, Owner, Snapshot, reason},
};
use crate::config::{Home, Quota};
use anyhow::{Result, ensure};
use jiff::Timestamp;
use rusqlite::{Connection, OpenFlags, OptionalExtension, TransactionBehavior, params};
use std::{
    fs,
    path::{Path, PathBuf},
    time::Duration,
};

const STORE: &str = "data/codex-quota.sqlite";
const APP_ID: i64 = 0x54545154; // TTQT

pub(super) fn local_database(home: &Home, name: &str) -> Result<PathBuf> {
    for suffix in ["-journal", "-wal", "-shm"] {
        home.local(Path::new(&format!("{name}{suffix}")))?;
    }
    home.local(Path::new(name))
}

pub(super) fn connect(file: &Path, write: bool) -> Result<Connection> {
    let mode = if write {
        fs::create_dir_all(file.parent().expect("quota directory"))?;
        OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_CREATE
    } else {
        OpenFlags::SQLITE_OPEN_READ_ONLY
    };
    let db = Connection::open_with_flags(
        file,
        mode | OpenFlags::SQLITE_OPEN_NO_MUTEX | OpenFlags::SQLITE_OPEN_NOFOLLOW,
    )?;
    db.busy_timeout(Duration::from_millis(300))?;
    db.execute_batch("PRAGMA trusted_schema=OFF; PRAGMA foreign_keys=ON; PRAGMA cache_size=-512;")?;
    if !write {
        db.execute_batch("PRAGMA query_only=ON;")?;
    }
    Ok(db)
}

fn open(file: &Path, write: bool) -> Result<Connection> {
    let mut db = connect(file, write)?;
    let id: i64 = db.pragma_query_value(None, "application_id", |r| r.get(0))?;
    let version: i64 = db.pragma_query_value(None, "user_version", |r| r.get(0))?;
    if write && id == 0 && version == 0 {
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        ensure!(
            !tx.prepare("SELECT 1 FROM sqlite_schema LIMIT 1")?
                .exists([])?
        );
        tx.pragma_update(None, "application_id", APP_ID)?;
        tx.execute_batch("
            CREATE TABLE snapshots(
                id INTEGER PRIMARY KEY,
                source TEXT NOT NULL DEFAULT 'codex' CHECK(source='codex'),
                account_key TEXT NOT NULL CHECK(length(account_key)=64),
                collection_method TEXT NOT NULL DEFAULT 'app_server' CHECK(collection_method='app_server'),
                first_seen_at INTEGER NOT NULL,
                captured_at INTEGER NOT NULL,
                fingerprint BLOB NOT NULL,
                allowed INTEGER,
                reached TEXT,
                failed INTEGER NOT NULL DEFAULT 0,
                UNIQUE(account_key,captured_at,fingerprint)
            ) STRICT;
            CREATE INDEX recent ON snapshots(account_key,id DESC);
            CREATE INDEX retention ON snapshots(captured_at);
            CREATE TABLE windows(
                snapshot_id INTEGER NOT NULL REFERENCES snapshots(id) ON DELETE CASCADE ON UPDATE CASCADE,
                limit_id TEXT NOT NULL,
                slot INTEGER NOT NULL CHECK(slot IN (0,1)),
                window_kind TEXT NOT NULL CHECK(window_kind IN ('weekly','short_term','unknown')),
                window_minutes INTEGER,
                used_percent INTEGER CHECK(used_percent BETWEEN 0 AND 100),
                resets_at INTEGER,
                PRIMARY KEY(snapshot_id,limit_id,slot)
            ) STRICT, WITHOUT ROWID;
            CREATE VIEW quota_history AS
                SELECT source,account_key,limit_id,window_kind,window_minutes,used_percent,
                       resets_at,captured_at,collection_method,first_seen_at
                FROM snapshots JOIN windows ON snapshots.id=windows.snapshot_id;
            PRAGMA user_version=1;
        ")?;
        tx.commit()?;
    } else {
        ensure!(id == APP_ID && version == 1);
    }
    Ok(db)
}

fn latest(db: &Connection, owner: &Owner, cfg: Quota) -> Result<Option<View>> {
    let Some((id, captured, allowed, reached, failed)) = db
        .query_row(
            "SELECT id,captured_at,allowed,reached,failed FROM snapshots
         WHERE account_key=?1 ORDER BY id DESC LIMIT 1",
            [&owner.key],
            |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    r.get::<_, i64>(1)?,
                    r.get(2)?,
                    r.get::<_, Option<String>>(3)?,
                    r.get::<_, bool>(4)?,
                ))
            },
        )
        .optional()?
    else {
        return Ok(None);
    };
    Timestamp::from_second(captured)?;
    let mut windows = [None; 2];
    let mut query = db.prepare(
        "SELECT slot, window_minutes, used_percent, resets_at
        FROM windows WHERE snapshot_id=?1 AND limit_id='codex'",
    )?;
    let mut rows = query.query([id])?;
    while let Some(row) = rows.next()? {
        let slot: usize = row.get(0)?;
        let w = Window {
            window_duration_mins: row.get(1)?,
            used_percent: row.get(2)?,
            resets_at: row.get(3)?,
        };
        ensure!(slot < 2 && w.used_percent.is_none_or(|p| p <= 100));
        if let Some(reset) = w.resets_at {
            Timestamp::from_second(reset)?;
        }
        windows[slot] = Some(w);
    }
    let bucket = Bucket {
        id: "codex".into(),
        windows,
        reached: reached.as_deref().map(reason),
    };
    let mut view = Snapshot {
        buckets: vec![bucket],
        allowed,
    }
    .view(captured);
    if failed {
        view.issue = Some(Issue::Network);
    }
    load_history(db, owner, id, &mut view, cfg)?;
    Ok(Some(view))
}

fn load_history(
    db: &Connection,
    owner: &Owner,
    id: i64,
    view: &mut View,
    cfg: Quota,
) -> Result<()> {
    let Some(captured) = view.captured_at else {
        return Ok(());
    };
    let mut query = db.prepare(
        "
        SELECT s.first_seen_at,s.captured_at,
               count(CASE WHEN w.window_minutes=10080 THEN 1 END),
               max(CASE WHEN w.window_minutes=10080 THEN w.used_percent END),
               max(CASE WHEN w.window_minutes=10080 THEN w.resets_at END),
               count(CASE WHEN w.window_minutes=300 THEN 1 END),
               max(CASE WHEN w.window_minutes=300 THEN w.used_percent END),
               max(CASE WHEN w.window_minutes=300 THEN w.resets_at END)
        FROM (
            SELECT id, first_seen_at, captured_at FROM snapshots
            WHERE account_key=?1 AND id<=?2 AND captured_at>=?3 ORDER BY id DESC LIMIT ?4
        ) s LEFT JOIN windows w ON w.snapshot_id=s.id AND w.limit_id='codex'
        GROUP BY s.id ORDER BY s.id DESC
    ",
    )?;
    let history = if cfg.adaptive_forecast {
        view.profiles = [
            vec![adaptive::Slot::default(); 168],
            vec![adaptive::Slot::default(); 168],
        ];
        adaptive::HISTORY_SECONDS
    } else {
        7 * MAX_HISTORY_SECONDS
    };
    let mut newer: [Option<Sample>; 2] = [None; 2];
    let max_gap = 3 * cfg.refresh_interval_seconds as i64;
    // Seven days at the minimum 30-second poll interval plus manual refreshes.
    let mut rows = query.query((&owner.key, id, captured.saturating_sub(history), 21_000))?;
    let mut count = 0;
    while let Some(row) = rows.next()? {
        count += 1;
        let first = row.get::<_, i64>(0)?;
        let last = row.get::<_, i64>(1)?;
        Timestamp::from_second(first)?;
        Timestamp::from_second(last)?;
        for (index, (column, duration)) in [(2, 10080), (5, 300)].into_iter().enumerate() {
            let window = if row.get::<_, i64>(column)? == 1 {
                Some(Window {
                    window_duration_mins: Some(duration),
                    used_percent: row.get(column + 1)?,
                    resets_at: row.get(column + 2)?,
                })
            } else {
                None
            };
            let sample = Sample {
                first,
                last,
                window,
            };
            if last
                >= captured.saturating_sub(if index == 0 {
                    7 * MAX_HISTORY_SECONDS
                } else {
                    MAX_HISTORY_SECONDS
                })
            {
                view.history[index].push(sample);
            }
            if cfg.adaptive_forecast && count <= PROFILE_ROWS {
                if let Some(next) = newer[index] {
                    adaptive::record(&mut view.profiles[index], sample, next, max_gap);
                }
                if first != last {
                    adaptive::record(
                        &mut view.profiles[index],
                        Sample {
                            last: first,
                            ..sample
                        },
                        Sample {
                            first: last,
                            ..sample
                        },
                        max_gap,
                    );
                }
                newer[index] = Some(sample);
            }
        }
    }
    Ok(())
}

pub(super) fn load(home: &Home, owner: &Owner, cfg: Quota) -> Result<Option<View>> {
    let file = local_database(home, STORE)?;
    if !file.try_exists()? {
        return Ok(None);
    }
    let mut db = open(&file, false)?;
    let tx = db.transaction()?;
    latest(&tx, owner, cfg)
}

pub(super) fn save(
    home: &Home,
    owner: &Owner,
    snapshot: &Snapshot,
    now: i64,
    cfg: Quota,
) -> Result<View> {
    let file = local_database(home, STORE)?;
    let mut db = open(&file, true)?;
    let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let fingerprint = blake3::hash(&serde_json::to_vec(snapshot)?);

    let view = snapshot.view(now);
    let cutoff = now - i64::from(cfg.history_days) * 86400;
    tx.execute("DELETE FROM snapshots WHERE captured_at < ?1", [cutoff])?;
    let previous = tx.query_row(
        "SELECT id,captured_at,fingerprint,failed,first_seen_at FROM snapshots WHERE account_key=?1 ORDER BY id DESC LIMIT 1",
        [&owner.key],
        |r| Ok((r.get::<_,i64>(0)?,r.get::<_,i64>(1)?,r.get::<_,Vec<u8>>(2)?,r.get::<_,bool>(3)?,r.get::<_,i64>(4)?)),
    ).optional()?;
    let max_gap = 3 * cfg.refresh_interval_seconds as i64;
    if let Some((id, last, digest, failed, first)) = previous
        && digest == fingerprint.as_bytes()
        && now >= last
        && now.saturating_sub(last) < max_gap
        && now.saturating_sub(first) <= max_gap
        && (!failed || now == last)
        && (!cfg.adaptive_forecast || now.div_euclid(3600) == last.div_euclid(3600))
    {
        if last != now || failed {
            tx.execute(
                "UPDATE snapshots SET captured_at=?1,failed=0 WHERE id=?2",
                (now, id),
            )?;
        }
    } else {
        // Multiple distinct replies can arrive during the same UTC second.
        let id: i64 = tx.query_row(
            "INSERT INTO snapshots(account_key,first_seen_at,captured_at,fingerprint,allowed,reached)
             VALUES(?1,?2,?2,?3,?4,?5)
             ON CONFLICT(account_key,captured_at,fingerprint) DO UPDATE SET
                 failed=0,id=(SELECT max(id)+1 FROM snapshots)
             RETURNING id",
            params![owner.key,now,fingerprint.as_bytes(),view.ordinary_allowed,view.reached],
            |r| r.get(0),
        )?;
        let mut insert = tx.prepare("INSERT INTO windows(snapshot_id,limit_id,slot,window_kind,window_minutes,used_percent,resets_at)
                                     VALUES(?1,?2,?3,?4,?5,?6,?7) ON CONFLICT(snapshot_id,limit_id,slot) DO NOTHING")?;
        for bucket in &snapshot.buckets {
            for (slot, w) in bucket.windows.iter().enumerate() {
                if let Some(w) = w {
                    insert.execute(params![
                        id,
                        bucket.id,
                        slot,
                        w.kind(),
                        w.window_duration_mins,
                        w.used_percent,
                        w.resets_at
                    ])?;
                }
            }
        }
    }
    let view = latest(&tx, owner, cfg)?.expect("saved quota snapshot");
    tx.commit()?;
    Ok(view)
}

pub(super) fn failure(home: &Home, owner: &Owner) -> Result<()> {
    let file = local_database(home, STORE)?;
    if file.try_exists()? {
        let db = open(&file, true)?;
        db.execute(
            "UPDATE snapshots SET failed=1 WHERE failed=0 AND id=(
            SELECT id FROM snapshots WHERE account_key=?1 ORDER BY id DESC LIMIT 1)",
            [&owner.key],
        )?;
    }
    Ok(())
}
