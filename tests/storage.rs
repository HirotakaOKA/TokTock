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
fn v3_rows_and_request_keys_survive_the_model_source_migration() {
    let dir = tempdir().unwrap();
    let p = dir.path().join("usage.sqlite3");
    let old = rusqlite::Connection::open(&p).unwrap();
    old.execute_batch(include_str!("../src/schema.sql"))
        .unwrap();
    old.execute_batch(
        "ALTER TABLE records ADD COLUMN request_key TEXT;
         CREATE INDEX requests ON records(request_key,event_key) WHERE request_key IS NOT NULL;
         INSERT INTO sources(id,path_key,root_key,provider) VALUES(1,'p','r','claude_code');
         INSERT INTO records(source_id,ordinal,provider,event_key,session_key,agent,model,
           input_uncached,cache_read,cache_write,output,reasoning,quality,kind,finalized,
           epoch,revision,chosen,request_key)
         VALUES(1,1,'claude_code','message','session','root','claude-test',
           2,3,5,7,0,'confirmed','assistant',1,0,'first',1,'request');
         PRAGMA user_version=3;",
    )
    .unwrap();
    drop(old);
    let initial = std::fs::read(&p).unwrap();
    assert!(db::reader(&p).is_err());
    assert_eq!(std::fs::read(&p).unwrap(), initial);
    db::writer(&p).unwrap();
    let db = db::reader(&p).unwrap();
    let (total, from_turn, request): (i64, bool, String) = db
        .query_row(
            "SELECT usage.total,usage.model_from_turn,records.request_key
         FROM usage JOIN records USING(event_key)",
            [],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .unwrap();
    assert_eq!((total, from_turn, request), (17, false, "request".into()));
    assert!(
        std::fs::read_dir(dir.path())
            .unwrap()
            .flatten()
            .any(|entry| entry
                .file_name()
                .to_string_lossy()
                .starts_with("toktock-v3-"))
    );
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
