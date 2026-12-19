use tempfile::tempdir;
use toktock::db;

#[test]
fn uninitialized_read_cannot_create_a_database() {
    let dir = tempdir().unwrap();
    let p = dir.path().join("usage.sqlite3");
    assert!(db::reader(&p).is_err());
    assert!(!p.exists());
    let writer = db::writer(&p).unwrap();
    let read = db::reader(&p).unwrap();
    assert!(read.execute("DELETE FROM sources", []).is_err());
    assert_eq!(
        writer
            .query_row("PRAGMA journal_mode", [], |r| r.get::<_, String>(0))
            .unwrap(),
        "wal"
    );
    db::integrity(&read).unwrap();
}

#[test]
fn unrelated_and_newer_databases_are_never_reinitialized() {
    let dir = tempdir().unwrap();
    let p = dir.path().join("usage.sqlite3");
    let raw = rusqlite::Connection::open(&p).unwrap();
    raw.execute_batch("CREATE TABLE other(value);INSERT INTO other VALUES(12);")
        .unwrap();
    assert!(db::writer(&p).is_err());
    assert_eq!(
        raw.query_row("SELECT value FROM other", [], |r| r.get::<_, i64>(0))
            .unwrap(),
        12
    );
    let other = dir.path().join("future.sqlite3");
    db::writer(&other)
        .unwrap()
        .execute_batch("PRAGMA user_version=200;")
        .unwrap();
    assert!(db::writer(&other).is_err());
    assert!(db::reader(&other).is_err());
}

#[test]
fn migration_leaves_a_readable_backup() {
    let dir = tempdir().unwrap();
    let p = dir.path().join("usage.sqlite3");
    let v1 = rusqlite::Connection::open(&p).unwrap();
    v1.execute_batch(include_str!("../src/schema.sql")).unwrap();
    v1.execute_batch(
        "INSERT INTO sources(path_key,root_key,provider) VALUES ('abc','root','codex');",
    )
    .unwrap();
    drop(v1);
    let writer = db::writer(&p).unwrap();
    assert_eq!(
        writer
            .query_row("SELECT count(*) FROM sources", [], |r| r.get::<_, i64>(0))
            .unwrap(),
        1
    );
    let copy = std::fs::read_dir(dir.path())
        .unwrap()
        .filter_map(Result::ok)
        .map(|e| e.path())
        .find(|s| s.extension().is_some_and(|e| e == "bak"))
        .unwrap();
    let b = rusqlite::Connection::open(copy).unwrap();
    assert_eq!(
        b.query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0))
            .unwrap(),
        1
    );
    assert_eq!(
        b.query_row("SELECT count(*) FROM sources", [], |r| r.get::<_, i64>(0))
            .unwrap(),
        1
    );
}
