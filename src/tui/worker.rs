use crate::{
    config::{Config, Home, is_link, roots},
    domain::Provider,
    scan::{self, Status},
};
use notify::{
    EventKind, EventKindMask, RecommendedWatcher, RecursiveMode, Watcher,
    event::{CreateKind, ModifyKind, RemoveKind},
};
use std::{
    fs,
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicU8, Ordering},
        mpsc::{self, Receiver, RecvTimeoutError, Sender},
    },
    thread,
    time::{Duration, Instant},
};

pub enum Command {
    Scan { verify: bool },
    Save(Box<Config>),
    Stop,
}

#[derive(Debug)]
pub enum Event {
    Started,
    Scanned(Box<Status>),
    Failed(String),
    Saved(Box<Config>),
    SaveFailed(String),
    Watching(bool),
}

enum Input {
    Request(Command),
    Changed,
}

pub struct Worker {
    requests: Sender<Input>,
    events: Receiver<Event>,
}

impl Worker {
    pub fn start(home: Home, cfg: Config) -> Self {
        let (requests, inbox) = mpsc::channel();
        let (out, events) = mpsc::channel();
        let sender = requests.clone();
        let report = out.clone();
        if thread::Builder::new()
            .name("collector".into())
            .spawn(move || collect(home, cfg, inbox, sender, report))
            .is_err()
        {
            let _ = out.send(Event::Failed(
                "Cannot start collection. Restart TokTock.".into(),
            ));
        }
        Self { requests, events }
    }

    pub fn request(&self, cmd: Command) -> bool {
        self.requests.send(Input::Request(cmd)).is_ok()
    }

    pub fn next_event(&self) -> Option<Event> {
        self.events.try_recv().ok()
    }
}

impl Drop for Worker {
    fn drop(&mut self) {
        self.request(Command::Stop);
    }
}

const QUIET: Duration = Duration::from_millis(300);
const MAX_DELAY: Duration = Duration::from_secs(2);
const DIRTY: u8 = 1;
const REWATCH: u8 = 2;

fn directory(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok_and(|m| m.is_dir() && !is_link(&m))
}

fn relevant(event: &notify::Event, paths: &[(Provider, PathBuf)]) -> bool {
    match event.kind {
        EventKind::Access(_) => false,
        EventKind::Create(CreateKind::Folder) | EventKind::Remove(RemoveKind::Folder) => true,
        kind => event.paths.iter().any(|p| {
            let Some(name) = p.file_name() else {
                return false;
            };
            let name = name.to_string_lossy().to_ascii_lowercase();
            name.ends_with(".jsonl")
                || (name.ends_with(".jsonl.zst")
                    && paths.iter().any(|(provider, root)| {
                        *provider == Provider::Codex && p.starts_with(root)
                    }))
                || (matches!(kind, EventKind::Modify(ModifyKind::Name(_))) && directory(p))
        }),
    }
}

fn watch(
    paths: &[(Provider, PathBuf)],
    sender: Sender<Input>,
    pending: Arc<AtomicU8>,
) -> Option<RecommendedWatcher> {
    if paths.is_empty() {
        return None;
    }
    let sources = paths.to_owned();
    let handler = move |event: notify::Result<notify::Event>| {
        let flag = match event {
            Err(_) => REWATCH,
            Ok(e)
                if e.need_rescan()
                    || e.paths
                        .iter()
                        .any(|p| sources.iter().any(|(_, root)| root == p)) =>
            {
                REWATCH
            }
            Ok(e) if relevant(&e, &sources) => DIRTY,
            _ => return,
        };
        if pending.fetch_or(flag, Ordering::Relaxed) == 0 {
            let _ = sender.send(Input::Changed);
        }
    };
    let options = notify::Config::default()
        .with_follow_symlinks(false)
        .with_event_kinds(EventKindMask::CORE);
    let mut watcher = RecommendedWatcher::new(handler, options).ok()?;
    let mut active = false;
    for (_, root) in paths {
        if watcher.watch(root, RecursiveMode::Recursive).is_ok() {
            active = true;
        }
    }
    active.then_some(watcher)
}

fn collect(
    home: Home,
    mut cfg: Config,
    inbox: Receiver<Input>,
    sender: Sender<Input>,
    out: Sender<Event>,
) {
    let pending = Arc::new(AtomicU8::new(0));
    let mut watcher = None;
    let mut watched = Vec::new();
    let mut refresh_watch = true;
    let mut periodic = Instant::now();
    let mut due = periodic;
    let mut burst_limit = None;
    loop {
        let verify = match inbox.recv_timeout(due.saturating_duration_since(Instant::now())) {
            Err(RecvTimeoutError::Disconnected) | Ok(Input::Request(Command::Stop)) => return,
            Ok(Input::Request(Command::Save(new))) => {
                if home.save(&new, &cfg).is_err() {
                    if out
                        .send(Event::SaveFailed(
                            "Cannot save. Check for settings changes and write access.".into(),
                        ))
                        .is_err()
                    {
                        return;
                    }
                    continue;
                }
                cfg = *new;
                if out.send(Event::Saved(Box::new(cfg.clone()))).is_err() {
                    return;
                }
                refresh_watch = true;
                false
            }
            Ok(Input::Request(Command::Scan { verify })) => verify,
            Ok(Input::Changed) => {
                refresh_watch |= pending.swap(0, Ordering::Relaxed) & REWATCH != 0;
                let now = Instant::now();
                let limit = *burst_limit.get_or_insert(periodic.min(now + MAX_DELAY));
                due = limit.min(now + QUIET);
                if now < due {
                    continue;
                }
                false
            }
            Err(RecvTimeoutError::Timeout) => false,
        };
        let paths: Vec<_> = roots(&cfg)
            .into_iter()
            .filter(|(_, p)| directory(p))
            .collect();
        if refresh_watch || watched != paths || (watcher.is_none() && !paths.is_empty()) {
            drop(watcher.take());
            watcher = watch(&paths, sender.clone(), pending.clone());
            watched = paths;
            refresh_watch = false;
            if out.send(Event::Watching(watcher.is_some())).is_err() {
                return;
            }
        }
        if out.send(Event::Started).is_err() {
            return;
        }
        let result = match scan::scan(&home, &cfg, verify) {
            Ok(status) => Event::Scanned(Box::new(status)),
            Err(_) => Event::Failed(
                "Scan failed. Check for other scans and verify the database path.".into(),
            ),
        };
        if out.send(result).is_err() {
            return;
        }
        periodic = Instant::now() + Duration::from_secs(cfg.general.refresh_interval_seconds);
        due = periodic;
        burst_limit = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use tempfile::{TempDir, tempdir};

    const CLAUDE: &str = r#"{"type":"assistant","message":{"id":"sample-1","usage":{"input_tokens":3,"output_tokens":4}}}
"#;
    const CODEX: &str = r#"{"type":"event_msg","payload":{"type":"token_count","info":{"last_token_usage":{"input_tokens":5,"output_tokens":6}}}}
"#;

    fn setup() -> (TempDir, Home, Config) {
        let dir = tempdir().unwrap();
        let home = Home::at(dir.path().into()).unwrap();
        let mut cfg = Config::default();
        cfg.general.refresh_interval_seconds = 3600;
        cfg.collectors.codex.enabled = false;
        cfg.collectors.claude_code.paths = vec![dir.path().join("source")];
        home.save(&cfg, &Config::default()).unwrap();
        (dir, home, cfg)
    }

    fn event(worker: &Worker) -> Event {
        worker.events.recv_timeout(Duration::from_secs(8)).unwrap()
    }

    fn scanned(worker: &Worker) -> Box<Status> {
        assert!(matches!(event(worker), Event::Started));
        match event(worker) {
            Event::Scanned(report) => report,
            unexpected => panic!("unexpected event {unexpected:?}"),
        }
    }

    fn stop(worker: Worker) {
        assert!(worker.request(Command::Stop));
        assert!(matches!(
            worker.events.recv_timeout(Duration::from_secs(8)),
            Err(RecvTimeoutError::Disconnected)
        ));
    }

    #[test]
    fn startup_rename_append_manual_verification() {
        let (dir, home, cfg) = setup();
        let root = dir.path().join("source");
        fs::create_dir(&root).unwrap();
        let worker = Worker::start(home, cfg);
        assert!(matches!(event(&worker), Event::Watching(true)));
        assert_eq!(scanned(&worker).events, 0);

        let temp = root.join("session.tmp");
        let log = root.join("session.JSONL");
        fs::write(&temp, CLAUDE).unwrap();
        fs::write(root.join("other.jsonl.zst"), b"ignored").unwrap();
        assert!(matches!(
            worker.events.recv_timeout(QUIET * 2),
            Err(RecvTimeoutError::Timeout)
        ));
        fs::rename(temp, &log).unwrap();
        let report = scanned(&worker);
        assert_eq!(report.total_tokens, 7, "{:?}", report.stats);

        let second = CLAUDE.replace("sample-1", "sample-2");
        fs::OpenOptions::new()
            .append(true)
            .open(&log)
            .unwrap()
            .write_all(second.as_bytes())
            .unwrap();
        let report = scanned(&worker);
        assert_eq!(report.total_tokens, 14);
        assert_eq!(report.stats.parsed_bytes, second.len() as u64);
        assert!(worker.request(Command::Scan { verify: true }));
        let report = scanned(&worker);
        assert_eq!(report.total_tokens, 14);
        assert_eq!(
            report.stats.parsed_bytes,
            (CLAUDE.len() + second.len()) as u64
        );
        assert!(worker.next_event().is_none());
        stop(worker);
    }

    #[test]
    fn continuous_writes_cannot_postpone_collection_indefinitely() {
        let (dir, home, cfg) = setup();
        let root = dir.path().join("source");
        fs::create_dir(&root).unwrap();
        let worker = Worker::start(home, cfg);
        assert!(matches!(event(&worker), Event::Watching(true)));
        assert_eq!(scanned(&worker).events, 0);
        fs::write(root.join("ready.jsonl"), CLAUDE).unwrap();
        let mut stream = fs::File::create(root.join("busy.jsonl")).unwrap();
        for _ in 0..40 {
            stream.write_all(b"{}\n").unwrap();
            stream.sync_data().unwrap();
            match worker.events.recv_timeout(Duration::from_millis(100)) {
                Err(RecvTimeoutError::Timeout) => continue,
                Ok(Event::Started) => {
                    let result = event(&worker);
                    assert!(
                        matches!(&result, Event::Scanned(s) if s.total_tokens == 7),
                        "{result:?}"
                    );
                    stop(worker);
                    return;
                }
                unexpected => panic!("unexpected event {unexpected:?}"),
            }
        }
        panic!("continuous writes starved the collector");
    }

    #[cfg(unix)]
    #[test]
    fn watches_ignore_linked_roots_and_subdirectories() {
        let (dir, home, mut cfg) = setup();
        let root = dir.path().join("source");
        let alias = dir.path().join("alias");
        let outside = dir.path().join("outside");
        fs::create_dir(&root).unwrap();
        fs::create_dir(&outside).unwrap();
        std::os::unix::fs::symlink(&outside, &alias).unwrap();
        std::os::unix::fs::symlink(&outside, root.join("nested")).unwrap();
        cfg.collectors.claude_code.paths.push(alias);
        let worker = Worker::start(home, cfg);
        assert!(matches!(event(&worker), Event::Watching(true)));
        assert_eq!(scanned(&worker).stats.skipped_links, 2);
        fs::write(outside.join("ignore.jsonl"), CLAUDE).unwrap();
        assert!(matches!(
            worker.events.recv_timeout(QUIET * 2),
            Err(RecvTimeoutError::Timeout)
        ));
        fs::write(root.join("include.jsonl"), CLAUDE).unwrap();
        let report = scanned(&worker);
        assert_eq!((report.files, report.total_tokens), (1, 7));
        stop(worker);
    }

    #[test]
    fn save_switches_roots_and_timer_recovers_missing_folder() {
        let (dir, home, cfg) = setup();
        let old = dir.path().join("source");
        fs::create_dir(&old).unwrap();
        let worker = Worker::start(home.clone(), cfg.clone());
        assert!(matches!(event(&worker), Event::Watching(true)));
        assert_eq!(scanned(&worker).stats.folders, 1);

        let mut changed = cfg;
        let new_root = dir.path().join("new");
        changed.collectors.claude_code.enabled = false;
        changed.collectors.codex.enabled = true;
        changed.collectors.codex.paths = vec![new_root.clone()];
        changed.general.refresh_interval_seconds = 2;
        assert!(worker.request(Command::Save(Box::new(changed.clone()))));
        assert!(matches!(event(&worker), Event::Saved(saved) if *saved == changed));
        assert_eq!(home.read().unwrap(), changed);
        assert!(matches!(event(&worker), Event::Watching(false)));
        assert_eq!(scanned(&worker).stats.missing_folders, 1);
        fs::write(old.join("ignore.jsonl"), CLAUDE).unwrap();
        assert!(matches!(
            worker.events.recv_timeout(QUIET * 2),
            Err(RecvTimeoutError::Timeout)
        ));
        fs::create_dir(&new_root).unwrap();
        assert!(matches!(event(&worker), Event::Watching(true)));
        let report = scanned(&worker);
        assert_eq!((report.stats.folders, report.files), (1, 0));
        fs::write(
            new_root.join("log.jsonl.zst"),
            zstd::encode_all(CODEX.as_bytes(), 1).unwrap(),
        )
        .unwrap();
        let report = scanned(&worker);
        assert_eq!(report.total_tokens, 11, "{:?}", report.stats);
        stop(worker);
    }

    #[test]
    fn save_conflict_preserves_external_change_and_scan_can_retry_after_lock() {
        let (_dir, home, cfg) = setup();
        let lock = home.lock("data/collector.lock").unwrap();
        let worker = Worker::start(home.clone(), cfg.clone());
        assert!(matches!(event(&worker), Event::Watching(false)));
        assert!(matches!(event(&worker), Event::Started));
        assert!(
            matches!(event(&worker), Event::Failed(msg) if !msg.contains(&*home.root().to_string_lossy()))
        );
        drop(lock);

        let mut other = cfg.clone();
        other.ui.theme = "mono".into();
        home.save(&other, &cfg).unwrap();
        let mut edited = cfg;
        edited.collectors.claude_code.enabled = false;
        assert!(worker.request(Command::Save(Box::new(edited))));
        assert!(
            matches!(event(&worker), Event::SaveFailed(msg) if !msg.contains(&*home.root().to_string_lossy()))
        );
        assert_eq!(home.read().unwrap(), other);
        assert!(worker.request(Command::Scan { verify: false }));
        assert_eq!(scanned(&worker).stats.missing_folders, 1);
        stop(worker);
    }
}
