mod stream;

use crate::{
    collectors::Cursor,
    config::{Config, Home, WRITABLE, is_link, roots},
    db,
    domain::{Issues, Provider},
};
use anyhow::{Context, Result, ensure};
use jiff::Timestamp;
use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};
use std::{
    fs::{self, File, Metadata, OpenOptions},
    io::{self, ErrorKind, Read, Seek, Write},
    path::{Path, PathBuf},
    time::UNIX_EPOCH,
};
use walkdir::WalkDir;

const PARSER: i64 = 5;

#[derive(Debug, Default, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Stats {
    pub folders: u64,
    pub missing_folders: u64,
    pub permission_errors: u64,
    pub read_errors: u64,
    pub unstable_files: u64,
    pub skipped_links: u64,
    pub unsupported_files: u64,
    pub updated_files: u64,
    pub unchanged_files: u64,
    pub removed_files: u64,
    pub retained_files: u64,
    pub parsed_bytes: u64,
    pub verified_bytes: u64,
}

impl Stats {
    pub fn errors(&self) -> u64 {
        self.permission_errors + self.read_errors + self.unstable_files
    }
    fn io_error(&mut self, e: &io::Error) {
        if e.kind() == ErrorKind::PermissionDenied {
            self.permission_errors += 1
        } else {
            self.read_errors += 1
        }
    }
}

#[derive(Default, Debug, Clone, Serialize, Deserialize)]
pub struct Status {
    pub last_scan_utc: Option<Timestamp>,
    pub last_success_utc: Option<Timestamp>,
    pub stats: Stats,
    pub files: u64,
    pub codex_files: u64,
    pub claude_files: u64,
    pub lines: u64,
    pub pending_files: u64,
    pub issues: Issues,
    pub events: u64,
    pub total_tokens: i64,
    pub undated_events: u64,
    pub undated_tokens: i64,
    pub unknown_model_events: u64,
    pub turn_model_events: u64,
    pub unknown_session_events: u64,
    pub partial_events: u64,
    pub derived_events: u64,
    pub unknown_events: u64,
    pub duplicate_records: u64,
    pub ambiguous_records: u64,
    pub conflicts: u64,
    pub unallocated_tokens: i64,
}

impl Status {
    pub fn stale(&self, now: Timestamp, refresh: u64) -> bool {
        self.last_success_utc
            .is_none_or(|t| now.duration_since(t).as_secs() > (refresh * 2 + 5) as i64)
    }
    pub fn warnings(&self) -> u64 {
        let i = self.issues;
        self.stats.errors()
            + self.stats.missing_folders
            + self.stats.unsupported_files
            + self.stats.skipped_links
            + self.stats.retained_files
            + self.pending_files
            + i.invalid_json
            + i.unsupported
            + i.missing_usage
            + i.invalid_usage
            + i.oversized
            + i.gaps
            + i.resets
            + self.ambiguous_records
            + self.conflicts
            + self.partial_events
            + self.unknown_events
            + self.undated_events
    }
}

pub fn status(db: &Connection) -> Result<Status> {
    let mut s = Status::default();
    if let Some((as_of, success, stats)) = db
        .query_row(
            "SELECT as_of_ms,last_success_ms,stats FROM collection WHERE id=1",
            [],
            |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    r.get::<_, Option<i64>>(1)?,
                    r.get::<_, String>(2)?,
                ))
            },
        )
        .optional()?
    {
        s.last_scan_utc = crate::clock::from_ms(as_of);
        s.last_success_utc = success.and_then(crate::clock::from_ms);
        s.stats = serde_json::from_str(&stats)?;
    }
    let mut stmt = db.prepare("SELECT provider,lines,pending,issues FROM sources")?;
    let mut rows = stmt.query([])?;
    while let Some(row) = rows.next()? {
        s.files += 1;
        if row.get::<_, String>(0)? == "codex" {
            s.codex_files += 1
        } else {
            s.claude_files += 1
        }
        s.lines += row.get::<_, u64>(1)?;
        s.pending_files += row.get::<_, u64>(2)?;
        let issues: Issues = serde_json::from_str(&row.get::<_, String>(3)?)?;
        macro_rules! sum_issues { ($($field:ident),*)=>{$(s.issues.$field=s.issues.$field.saturating_add(issues.$field);)*}; }
        sum_issues!(
            invalid_json,
            unsupported,
            missing_usage,
            invalid_usage,
            oversized,
            replayed,
            resets,
            gaps,
            excluded_tokens
        );
    }
    db.query_row("SELECT COUNT(*),COALESCE(SUM(total),0),COUNT(*) FILTER (WHERE time_ms IS NULL),
        COALESCE(SUM(total) FILTER (WHERE time_ms IS NULL),0),COUNT(*) FILTER (WHERE model='unknown'),
        COUNT(*) FILTER (WHERE quality='partial'),COUNT(*) FILTER (WHERE quality='derived'),
        COUNT(*) FILTER (WHERE quality='unknown'), COUNT(*) FILTER (WHERE session_key IN (?1,?2)),
        COUNT(*) FILTER (WHERE model_from_turn=1)
        FROM usage",[Provider::Codex.unknown_session(), Provider::ClaudeCode.unknown_session()],|r|{
        s.events=r.get(0)?;s.total_tokens=r.get(1)?;s.undated_events=r.get(2)?;s.undated_tokens=r.get(3)?;
        s.unknown_model_events=r.get(4)?;s.partial_events=r.get(5)?;s.derived_events=r.get(6)?;s.unknown_events=r.get(7)?;
        s.unknown_session_events=r.get(8)?;s.turn_model_events=r.get(9)?;
        Ok(())
    })?;
    db.query_row("SELECT COUNT(*) FILTER (WHERE chosen=0 OR covered=1),COUNT(*) FILTER (WHERE chosen=1 AND covered=2),
        COUNT(*) FILTER (WHERE chosen=1 AND conflict=1), COALESCE(SUM(total) FILTER(WHERE chosen=1 AND covered=2),0)
        FROM records",[],|r|{
        s.duplicate_records=r.get(0)?;s.ambiguous_records=r.get(1)?;s.conflicts=r.get(2)?;s.unallocated_tokens=r.get(3)?;Ok(())
    })?;
    Ok(s)
}

#[derive(Default)]
struct Progress {
    committed: u64,
    prefix: String,
    cursor: Cursor,
    issues: Issues,
    lines: u64,
    pending: bool,
}

#[derive(Eq, PartialEq)]
struct Stamp {
    identity: String,
    bytes: u64,
    modified_ns: i64,
}

impl Stamp {
    fn path(path: &Path) -> io::Result<Self> {
        #[cfg(windows)]
        {
            Self::opened(&crate::windows::open_attributes(path)?)
        }
        #[cfg(not(windows))]
        {
            Ok(Self::from(&fs::symlink_metadata(path)?))
        }
    }

    fn opened(file: &File) -> io::Result<Self> {
        let metadata = file.metadata()?;
        #[cfg(windows)]
        {
            Ok(Self::new(&metadata, crate::windows::file_stamp(file)?))
        }
        #[cfg(not(windows))]
        {
            Ok(Self::from(&metadata))
        }
    }

    #[cfg(not(windows))]
    fn from(m: &Metadata) -> Self {
        #[cfg(unix)]
        let identity = {
            use std::os::unix::fs::MetadataExt;
            format!("{}-{}-{}-{}", m.dev(), m.ino(), m.ctime(), m.ctime_nsec())
        };
        #[cfg(not(unix))]
        let identity = String::new();
        Self::new(m, identity)
    }

    fn new(m: &Metadata, identity: String) -> Self {
        let modified_ns = m
            .modified()
            .ok()
            .and_then(|d| d.duration_since(UNIX_EPOCH).ok())
            .and_then(|d| i64::try_from(d.as_nanos()).ok())
            .unwrap_or(0);
        Self {
            identity,
            bytes: m.len(),
            modified_ns,
        }
    }
}

struct Previous {
    id: i64,
    stamp: Stamp,
    parser: i64,
    progress: Progress,
}

fn previous(db: &Connection, key: &str) -> Result<Option<Previous>> {
    let mut stmt=db.prepare_cached("SELECT id,identity,bytes,modified_ns,parser,committed,prefix,cursor,issues,lines,pending FROM sources WHERE path_key=?")?;
    let mut rows = stmt.query([key])?;
    let Some(r) = rows.next()? else {
        return Ok(None);
    };
    let parser = r.get(4)?;
    let progress = if parser == PARSER {
        Progress {
            committed: r.get(5)?,
            prefix: r.get(6)?,
            cursor: serde_json::from_str(&r.get::<_, String>(7)?)?,
            issues: serde_json::from_str(&r.get::<_, String>(8)?)?,
            lines: r.get(9)?,
            pending: r.get(10)?,
        }
    } else {
        Progress::default()
    };
    Ok(Some(Previous {
        id: r.get(0)?,
        stamp: Stamp {
            identity: r.get(1)?,
            bytes: r.get(2)?,
            modified_ns: r.get(3)?,
        },
        parser,
        progress,
    }))
}

fn path_id(p: Provider, path: &Path) -> String {
    let mut h = blake3::Hasher::new();
    h.update(p.name().as_bytes());
    h.update(path.as_os_str().as_encoded_bytes());
    h.finalize().to_hex().to_string()
}

fn open_log(path: &Path) -> io::Result<File> {
    let mut options = OpenOptions::new();
    options.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        let flags = rustix::fs::OFlags::NOFOLLOW | rustix::fs::OFlags::NONBLOCK;
        options.custom_flags(flags.bits() as i32);
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        options.custom_flags(windows_sys::Win32::Storage::FileSystem::FILE_FLAG_OPEN_REPARSE_POINT);
    }
    let file = options.open(path)?;
    let meta = file.metadata()?;
    if !meta.is_file() || is_link(&meta) {
        return Err(ErrorKind::InvalidInput.into());
    }
    #[cfg(windows)]
    if !crate::windows::is_current_user(&file)? {
        return Err(ErrorKind::PermissionDenied.into());
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        if meta.uid() != rustix::process::geteuid().as_raw() {
            return Err(ErrorKind::PermissionDenied.into());
        }
    }
    Ok(file)
}

fn reconcile(tx: &Connection) -> Result<()> {
    tx.execute_batch(include_str!("reconcile.sql"))?;
    if tx.query_row("SELECT EXISTS(SELECT 1 FROM unmatched)", [], |r| {
        r.get::<_, bool>(0)
    })? {
        let mut legacy=tx.prepare_cached(
            "SELECT id,session_key,source_id,epoch,total,output,time_ms,endpoint FROM records
             WHERE session_key IN affected AND kind IN ('increment','snapshot') AND chosen=1 AND covered=0
             ORDER BY time_ms IS NULL,time_ms,ordinal,event_key")?;
        let mut matches = tx.prepare_cached(include_str!("pair.sql"))?;
        let mut hold = tx.prepare_cached("INSERT INTO uncertain VALUES (?)")?;
        let mut rows = legacy.query([])?;
        while let Some(r) = rows.next()? {
            if matches.execute(params![
                r.get_ref(1)?,
                r.get_ref(3)?,
                r.get_ref(4)?,
                r.get_ref(5)?,
                r.get_ref(7)?,
                r.get_ref(6)?,
                r.get_ref(2)?
            ])? == 1
            {
                hold.execute([r.get_ref(0)?])?;
            }
        }
    }
    tx.execute_batch(
        "UPDATE records SET covered=2 WHERE id IN uncertain;
        DELETE FROM uncertain; DELETE FROM unmatched; DELETE FROM affected;",
    )?;
    Ok(())
}

struct Scanner<'a> {
    db: &'a mut Connection,
    stats: Stats,
    verify: bool,
}

impl Scanner<'_> {
    fn read_file(
        &mut self,
        p: Provider,
        root_key: &str,
        path: &Path,
        compressed: bool,
    ) -> Result<()> {
        let key = path_id(p, path);
        if self
            .db
            .prepare_cached("INSERT OR IGNORE INTO seen VALUES(?,?)")?
            .execute(params![&key, root_key])?
            == 0
        {
            return Ok(());
        }
        let stamp = Stamp::path(path)?;
        let prev = previous(self.db, &key)?;
        if !self.verify
            && stamp.modified_ns != 0
            && prev
                .as_ref()
                .is_some_and(|v| v.parser == PARSER && v.stamp == stamp)
        {
            self.stats.unchanged_files += 1;
            return Ok(());
        }
        let mut file = open_log(path)?;
        if Stamp::opened(&file)? != stamp {
            self.stats.unstable_files += 1;
            return Ok(());
        }
        let mut progress = Progress::default();
        let mut hash = blake3::Hasher::new();
        let mut rebuild = true;
        let id = prev.as_ref().map(|v| v.id);
        if let Some(v) = prev.filter(|v| {
            !self.verify
                && !compressed
                && v.parser == PARSER
                && stamp.bytes > v.stamp.bytes
                && v.progress.committed <= v.stamp.bytes
        }) {
            let count = v.progress.committed;
            hash.update_reader((&mut file).take(count))?;
            self.stats.verified_bytes += count;
            if hash.finalize().to_hex().as_str() == v.progress.prefix {
                progress = v.progress;
                rebuild = false;
            } else {
                file.rewind()?;
                hash.reset();
            }
        }
        let tx = self.db.transaction()?;
        let source = match id {
            Some(id) => {
                if rebuild {
                    tx.execute("DELETE FROM records WHERE source_id=?", [id])?;
                }
                id
            }
            None => {
                tx.execute(
                    "INSERT INTO sources (path_key,root_key,provider) VALUES (?,?,?)",
                    params![key, root_key, p.name()],
                )?;
                tx.last_insert_rowid()
            }
        };
        let remaining = stamp.bytes.saturating_sub(progress.committed);
        let stream = (&mut file).take(remaining);
        let parsed = if compressed {
            let mut decoded = zstd::stream::read::Decoder::new(stream)?;
            decoded.window_log_max(24)?;
            stream::process(&tx, source, p, decoded, &mut progress, hash, true)?
        } else {
            stream::process(&tx, source, p, stream, &mut progress, hash, false)?
        };
        if Stamp::opened(&file)? != stamp || Stamp::path(path)? != stamp {
            self.stats.unstable_files += 1;
            return Ok(());
        }
        tx.execute("UPDATE sources SET root_key=?,identity=?,bytes=?,modified_ns=?,committed=?,prefix=?,cursor=?,issues=?,pending=?,lines=?,parser=? WHERE id=?",
            params![root_key,stamp.identity,stamp.bytes,stamp.modified_ns,progress.committed,progress.prefix,
                serde_json::to_string(&progress.cursor)?,serde_json::to_string(&progress.issues)?,progress.pending,progress.lines,PARSER,source])?;
        reconcile(&tx)?;
        tx.commit()?;
        self.stats.parsed_bytes += parsed;
        self.stats.updated_files += 1;
        Ok(())
    }
    fn collect(&mut self, provider: Provider, root: &Path) -> Result<()> {
        match fs::symlink_metadata(root) {
            Ok(m) if is_link(&m) => {
                self.stats.skipped_links += 1;
                return Ok(());
            }
            Ok(m) if !m.is_dir() => {
                self.stats.read_errors += 1;
                return Ok(());
            }
            Ok(_) => {}
            Err(e) if e.kind() == ErrorKind::NotFound => {
                self.stats.missing_folders += 1;
                return Ok(());
            }
            Err(e) => {
                self.stats.io_error(&e);
                return Ok(());
            }
        }
        self.stats.folders += 1;
        let root_key = path_id(provider, root);
        let mut complete = true;
        let mut walker = WalkDir::new(root)
            .follow_root_links(false)
            .follow_links(false)
            .max_open(12)
            .into_iter();
        while let Some(item) = walker.next() {
            let entry = match item {
                Ok(e) => e,
                Err(e) => {
                    complete = false;
                    if let Some(io) = e.io_error() {
                        self.stats.io_error(io)
                    } else {
                        self.stats.read_errors += 1
                    }
                    continue;
                }
            };
            let ft = entry.file_type();
            #[cfg(windows)]
            let link = ft.is_symlink() || entry.metadata().map(|m| is_link(&m)).unwrap_or(true);
            #[cfg(not(windows))]
            let link = ft.is_symlink();
            if link {
                self.stats.skipped_links += 1;
                if ft.is_dir() {
                    walker.skip_current_dir()
                }
                continue;
            }
            if !ft.is_file() {
                continue;
            }
            let name = entry.file_name().to_string_lossy().to_ascii_lowercase();
            let compressed = provider == Provider::Codex && name.ends_with(".jsonl.zst");
            if !compressed && !name.ends_with(".jsonl") {
                if name.contains(".jsonl.") {
                    self.stats.unsupported_files += 1
                }
                continue;
            }
            if let Err(err) = self.read_file(provider, &root_key, entry.path(), compressed) {
                if let Some(e) = err.downcast_ref::<io::Error>() {
                    self.stats.io_error(e);
                } else {
                    return Err(err);
                }
            }
        }
        if complete {
            self.db
                .execute("INSERT OR IGNORE INTO refreshed VALUES (?)", [root_key])?;
        }
        Ok(())
    }

    fn finish(&mut self) -> Result<Status> {
        let tx = self.db.transaction()?;
        // A previously scanned file may now be under a different configured directory.
        tx.execute(
            "UPDATE sources SET root_key=seen.root_key FROM seen
             WHERE sources.path_key=seen.path_key AND sources.root_key!=seen.root_key",
            [],
        )?;
        self.stats.removed_files = tx.execute(
            "DELETE FROM sources WHERE root_key IN refreshed AND path_key NOT IN (SELECT path_key FROM seen)",
            [],
        )? as u64;
        if self.stats.removed_files > 0 {
            reconcile(&tx)?;
        }
        self.stats.retained_files = tx.query_row(
            "SELECT count(*) FROM sources WHERE path_key NOT IN (SELECT path_key FROM seen)",
            [],
            |r| r.get(0),
        )?;
        let now = crate::clock::floor_ms(Timestamp::now());
        let success = (self.stats.errors() == 0 && self.stats.folders > 0).then_some(now);
        tx.execute("INSERT INTO collection(id,as_of_ms,last_success_ms,stats) VALUES(1,?,?,?)
             ON CONFLICT(id) DO UPDATE SET as_of_ms=excluded.as_of_ms,
             last_success_ms=COALESCE(excluded.last_success_ms,collection.last_success_ms),stats=excluded.stats",
             params![now,success,serde_json::to_string(&self.stats)?])?;
        tx.commit()?;
        status(self.db)
    }
}

fn collect_into(path: &Path, cfg: &Config, verify: bool) -> Result<Status> {
    let mut db = db::writer(path)?;
    db.execute_batch(include_str!("prepare.sql"))?;
    db.execute(
        "INSERT INTO anonymous VALUES(?)",
        [Provider::Codex.unknown_session()],
    )?;
    let mut scanner = Scanner {
        db: &mut db,
        stats: Stats::default(),
        verify,
    };
    for (provider, root) in roots(cfg) {
        scanner.collect(provider, &root)?
    }
    scanner.finish()
}

pub fn scan(home: &Home, cfg: &Config, verify: bool) -> Result<Status> {
    let _lock = home.lock("data/collector.lock")?;
    let path = home.database(cfg)?;
    let report = collect_into(&path, cfg, verify)?;
    if cfg.storage.diagnostic_log {
        let folder = home.local(Path::new("logs"))?;
        fs::create_dir_all(&folder).context(WRITABLE)?;
        let mut file = tempfile::NamedTempFile::new_in(folder)?;
        file.write_all(&serde_json::to_vec_pretty(&report)?)?;
        file.persist(home.local(Path::new("logs/diagnostics.json"))?)
            .context(WRITABLE)?;
    }
    Ok(report)
}

pub fn rebuild(home: &Home, cfg: &Config) -> Result<Status> {
    let _lock = home.lock("data/collector.lock")?;
    let data = home.local(Path::new("data"))?;
    let dir = tempfile::Builder::new()
        .prefix("rebuild-")
        .tempdir_in(data)?;
    let path = dir.path().join("usage.sqlite3");
    let report = collect_into(&path, cfg, true)?;
    ensure!(
        report.stats.errors() == 0 && report.files > 0 && report.events > 0,
        "No usable records or a read error. TokTock kept the previous database."
    );
    db::integrity(&db::reader(&path)?)?;
    let mut changed = cfg.clone();
    changed.storage.path = PathBuf::from(path.strip_prefix(home.root())?);
    let _ = dir.keep();
    home.save(&changed, cfg)?;
    Ok(report)
}
