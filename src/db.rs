use crate::config::WRITABLE;
use anyhow::{Context, Result, ensure};
use rusqlite::{Connection, MAIN_DB, OpenFlags};
use std::{fs, path::Path, time::Duration};

const APP_ID: i64 = 0x544f4b54;
const SCHEMA: i64 = 4;

fn version(db: &Connection) -> Result<i64> {
    let id: i64 = db
        .pragma_query_value(None, "application_id", |r| r.get(0))
        .context("Cannot read the database. Run toktock doctor, then toktock rebuild if needed.")?;
    let version: i64 = db.pragma_query_value(None, "user_version", |r| r.get(0))?;
    if id == 0 && version == 0 {
        let empty: bool =
            db.query_row("SELECT NOT EXISTS(SELECT 1 FROM sqlite_master)", [], |r| {
                r.get(0)
            })?;
        if empty {
            return Ok(0);
        }
    }
    ensure!(id == APP_ID, "Choose a TokTock database.");
    ensure!(
        (1..=SCHEMA).contains(&version),
        "Unsupported database version. Try a newer version of TokTock."
    );
    Ok(version)
}

fn configure(db: &Connection) -> Result<()> {
    db.busy_timeout(Duration::from_secs(3))?;
    db.execute_batch("PRAGMA trusted_schema=OFF; PRAGMA cache_size=-4096; PRAGMA temp_store=FILE; PRAGMA foreign_keys=ON;")?;
    Ok(())
}

pub fn reader(path: &Path) -> Result<Connection> {
    let db = Connection::open_with_flags(
        path,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
    .context("Cannot open the database. Run toktock scan first.")?;
    configure(&db)?;
    db.execute_batch("PRAGMA query_only=ON;")?;
    ensure!(
        version(&db)? == SCHEMA,
        "Run toktock scan to update the database first."
    );
    Ok(db)
}

pub fn writer(path: &Path) -> Result<Connection> {
    let dir = path.parent().context(WRITABLE)?;
    fs::create_dir_all(dir).context(WRITABLE)?;
    let mut db = Connection::open_with_flags(
        path,
        OpenFlags::SQLITE_OPEN_READ_WRITE
            | OpenFlags::SQLITE_OPEN_CREATE
            | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
    .context(WRITABLE)?;
    configure(&db)?;
    let v = version(&db)?;
    if v > 0 && v < SCHEMA {
        let backup = tempfile::Builder::new()
            .prefix(&format!("toktock-v{v}-"))
            .suffix(".bak")
            .tempfile_in(dir)?;
        db.backup(
            MAIN_DB,
            backup.path(),
            None::<fn(rusqlite::backup::Progress)>,
        )?;
        let snapshot =
            Connection::open_with_flags(backup.path(), OpenFlags::SQLITE_OPEN_READ_ONLY)?;
        integrity(&snapshot)?;
        drop(snapshot);
        backup.keep()?;
    }
    let mode: String = db.query_row("PRAGMA journal_mode=WAL", [], |r| r.get(0))?;
    ensure!(
        mode == "wal",
        "Choose a local folder that supports SQLite WAL mode."
    );
    db.execute_batch("PRAGMA synchronous=FULL; PRAGMA journal_size_limit=16777216;")?;
    if v < SCHEMA {
        let tx = db.transaction()?;
        if v == 0 {
            tx.execute_batch(include_str!("schema.sql"))?;
        }
        if v < 2 {
            tx.execute_batch("CREATE INDEX models ON records(model,time_ms) WHERE chosen=1 AND covered=0;
        CREATE INDEX providers ON records(provider,time_ms) WHERE chosen=1 AND covered=0;
        CREATE INDEX responses ON records(session_key,total,time_ms) WHERE chosen=1 AND kind='record';
        CREATE INDEX sessions ON records(session_key,time_ms) WHERE chosen=1 AND covered=0;
        PRAGMA user_version=2;")?;
        }
        if v < 3 {
            tx.execute_batch(
                "ALTER TABLE records ADD COLUMN request_key TEXT;
                CREATE INDEX requests ON records(request_key,event_key) WHERE request_key IS NOT NULL;
                PRAGMA user_version=3;",
            )?;
        }
        tx.execute_batch(include_str!("model_source.sql"))?;
        tx.commit()?;
    }
    Ok(db)
}

pub fn integrity(db: &Connection) -> Result<()> {
    let check: String = db.query_row("PRAGMA quick_check(1)", [], |r| r.get(0))?;
    ensure!(
        check == "ok",
        "Database check failed. Check the source logs and run toktock rebuild."
    );
    ensure!(
        !db.prepare("PRAGMA foreign_key_check")?.exists([])?,
        "The database contains a reference to a missing record."
    );
    Ok(())
}
