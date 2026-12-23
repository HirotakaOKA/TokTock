//! One bounded JSON-lines pipe. The child and its reader belong to the worker.
use super::{
    Issue, Result,
    account::{METHOD, Usage},
    protocol::{self, Owner, Snapshot},
};
use notify::{EventKindMask, RecommendedWatcher, RecursiveMode, Watcher};
use serde_json::{Value, json};
use std::{
    env,
    ffi::OsStr,
    io::{BufRead, BufReader, Read, Write},
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU64, Ordering},
        mpsc::{self, Receiver, RecvTimeoutError, SyncSender},
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

const RPC_TIMEOUT: Duration = Duration::from_secs(8);
const MAX_LINE: usize = 1024 * 1024;

pub(super) fn select_candidate<T>(
    primary: Option<PathBuf>,
    limits: bool,
    mut open: impl FnMut(&Path) -> Result<T>,
    mut verify: impl FnMut(&mut T) -> Result<()>,
    fallback: impl FnOnce() -> Option<PathBuf>,
    same_home: impl Fn(&T, &T) -> bool,
) -> Result<T> {
    let Some(path) = primary else {
        if !limits {
            return Err(Issue::Missing);
        }
        let mut candidate = open(&fallback().ok_or(Issue::Missing)?)?;
        verify(&mut candidate)?;
        return Ok(candidate);
    };
    let mut candidate = open(&path)?;
    if !limits {
        return Ok(candidate);
    }
    match verify(&mut candidate) {
        Ok(()) => Ok(candidate),
        Err(Issue::Incompatible) => {
            let Some(other) = fallback() else {
                return Err(Issue::Incompatible);
            };
            if path.as_os_str().eq_ignore_ascii_case(other.as_os_str())
                || path
                    .canonicalize()
                    .ok()
                    .zip(other.canonicalize().ok())
                    .is_some_and(|(a, b)| a.as_os_str().eq_ignore_ascii_case(b.as_os_str()))
            {
                return Err(Issue::Incompatible);
            }
            let mut replacement = open(&other)?;
            if !same_home(&candidate, &replacement) {
                return Err(Issue::Identity);
            }
            verify(&mut replacement)?;
            if !same_home(&candidate, &replacement) {
                return Err(Issue::Changed);
            }
            Ok(replacement)
        }
        Err(error) => Err(error),
    }
}

fn resolve(path: &OsStr, cwd: &Path, portable: &Path) -> Option<PathBuf> {
    let cwd = cwd.canonicalize().ok()?;
    let portable = portable.canonicalize().ok()?;
    let trusted = |p: &Path| {
        p.is_absolute()
            && ![&cwd, &portable].iter().any(|dir| {
                p == dir.as_path()
                    || cfg!(windows) && p.as_os_str().eq_ignore_ascii_case(dir.as_os_str())
            })
    };
    env::split_paths(path).find_map(|dir| {
        if !dir.is_absolute() {return None}
        #[cfg(windows)]
        if !crate::windows::local_drive(&dir) {return None}
        let dir = dir.canonicalize().ok()?;
        if !trusted(&dir) {return None}
        // The npm shim is a script. Execute its native package without invoking cmd.exe.
        #[cfg(windows)]
        let names = [
            "codex.exe",
            "node_modules/@openai/codex/node_modules/@openai/codex-win32-x64/vendor/x86_64-pc-windows-msvc/bin/codex.exe",
            "node_modules/@openai/codex-win32-x64/vendor/x86_64-pc-windows-msvc/bin/codex.exe",
            "node_modules/@openai/codex/node_modules/@openai/codex-win32-x64/vendor/x86_64-pc-windows-msvc/codex/codex.exe",
            "node_modules/@openai/codex-win32-x64/vendor/x86_64-pc-windows-msvc/codex/codex.exe",
            "node_modules/@openai/codex/vendor/x86_64-pc-windows-msvc/codex/codex.exe",
        ];
        #[cfg(not(windows))]
        let names = ["codex"];
        names.into_iter().find_map(|name| {
            let exe = dir.join(name).canonicalize().ok()?;
            if !trusted(exe.parent()?) || !exe.is_file() {return None}
            #[cfg(windows)]
            if !crate::windows::local_drive(&exe) || !exe.extension()?.eq_ignore_ascii_case(OsStr::new("exe")) {
                return None
            }
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                if exe.metadata().ok()?.permissions().mode() & 0o111 == 0 {return None}
            }
            Some(exe)
        })
    })
}

fn validate_environment() -> Result<()> {
    // Never turn an environment-selected API/gateway identity into a different saved login.
    if [
        "OPENAI_API_KEY",
        "CODEX_API_KEY",
        "OPENAI_BASE_URL",
        "CODEX_ACCESS_TOKEN",
    ]
    .iter()
    .any(|key| env::var_os(key).is_some_and(|v| !v.is_empty()))
    {
        return Err(Issue::Provider);
    }
    if env::var_os("CODEX_HOME").is_some_and(|home| !Path::new(&home).is_absolute()) {
        return Err(Issue::Identity);
    }
    Ok(())
}

fn command(exe: &Path) -> Result<Command> {
    let mut cmd = Command::new(exe);
    cmd.current_dir(exe.parent().ok_or(Issue::Missing)?)
        .env_clear();
    for key in [
        "SystemRoot",
        "WINDIR",
        "SystemDrive",
        "USERPROFILE",
        "APPDATA",
        "LOCALAPPDATA",
        "TEMP",
        "TMP",
        "TMPDIR",
        "HOME",
        "PATH",
        "CODEX_HOME",
        "XDG_CONFIG_HOME",
        "XDG_RUNTIME_DIR",
        "XDG_DATA_HOME",
        "DBUS_SESSION_BUS_ADDRESS",
        "SSL_CERT_FILE",
        "SSL_CERT_DIR",
    ] {
        if let Some(v) = env::var_os(key) {
            cmd.env(key, v);
        }
    }
    #[cfg(unix)]
    {
        // The official npm launcher can hold the pipe open through its child.
        // Give just this connection a group so a hung server can be reaped too.
        use std::os::unix::process::CommandExt;
        cmd.process_group(0);
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(windows_sys::Win32::System::Threading::CREATE_NO_WINDOW);
    }
    cmd.args(["app-server", "--stdio"]);
    for flag in [
        "analytics.enabled=false",
        "check_for_update_on_startup=false",
        "features.apps=false",
        "features.plugins=false",
        "features.remote_control=false",
        "features.in_app_updates=false",
        "otel.exporter=\"none\"",
        "otel.trace_exporter=\"none\"",
        "otel.metrics_exporter=\"none\"",
    ] {
        cmd.args(["-c", flag]);
    }
    cmd.stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    Ok(cmd)
}

#[derive(Default)]
struct Signals {
    dirty: AtomicBool,
    changed: AtomicBool,
    closed: AtomicBool,
    routing_ready: AtomicU64,
}

struct Reply {
    id: u64,
    result: Result<Value>,
}

fn incoming(mut v: Value, events: &Signals, tx: &SyncSender<Reply>) -> Result<()> {
    if let Some(method) = v["method"].as_str() {
        // This is a read-only client. It cannot approve or service server requests.
        if !v["id"].is_null() {
            return Err(Issue::Protocol);
        }
        match method {
            "account/rateLimits/updated" => events.dirty.store(true, Ordering::Release),
            "account/updated" if v["params"]["reason"] == "workspaceRoutingReady" => {
                events.routing_ready.fetch_add(1, Ordering::Release);
            }
            "account/updated" | "account/login/completed" | "account/gatewayOAuth/changed" => {
                events.changed.store(true, Ordering::Release)
            }
            _ => (),
        }
        return Ok(());
    }
    let id = v["id"].as_u64().ok_or(Issue::Protocol)?;
    let result = if let Some(error) = v.get("error") {
        Err(match error["code"].as_i64() {
            Some(-32601) => Issue::Unsupported,
            Some(-32602) => Issue::Protocol,
            Some(-32600) => Issue::Unavailable,
            _ => Issue::Network,
        })
    } else {
        v.get_mut("result")
            .filter(|r| r.is_object())
            .map(Value::take)
            .ok_or(Issue::Protocol)
    };
    tx.try_send(Reply { id, result })
        .map_err(|_| Issue::Protocol)
}

fn receive(
    pipe: impl Read,
    events: &Signals,
    tx: &SyncSender<Reply>,
    worker: &thread::Thread,
) -> Result<()> {
    let mut pipe = BufReader::new(pipe);
    let mut line = Vec::with_capacity(4096);
    loop {
        line.clear();
        let n = pipe
            .by_ref()
            .take(MAX_LINE as u64 + 1)
            .read_until(b'\n', &mut line)
            .map_err(|_| Issue::Closed)?;
        if n == 0 {
            return Err(Issue::Closed);
        }
        if n > MAX_LINE || !line.ends_with(b"\n") {
            return Err(Issue::Protocol);
        }
        incoming(
            serde_json::from_slice(&line).map_err(|_| Issue::Protocol)?,
            events,
            tx,
        )?;
        worker.unpark();
    }
}

// Observe directory change signals only. Never open or parse Codex credentials.
fn changes(home: &Path, events: Arc<Signals>) -> Option<RecommendedWatcher> {
    if !home.is_absolute() || home.parent().is_none() {
        return None;
    }
    #[cfg(windows)]
    if !crate::windows::local_drive(home) {
        return None;
    }
    let worker = thread::current();
    let callback = move |result: notify::Result<notify::Event>| {
        if result.is_err()
            || result.is_ok_and(|e| {
                e.need_rescan()
                    || e.paths.iter().any(|p| {
                        p.file_name().is_some_and(|n| {
                            n.eq_ignore_ascii_case("auth.json")
                                || n.eq_ignore_ascii_case("config.toml")
                        })
                    })
            })
        {
            events.changed.store(true, Ordering::Release);
            worker.unpark();
        }
    };
    let cfg = notify::Config::default()
        .with_follow_symlinks(false)
        .with_event_kinds(EventKindMask::CORE);
    let mut watcher = RecommendedWatcher::new(callback, cfg).ok()?;
    watcher.watch(home, RecursiveMode::NonRecursive).ok()?;
    Some(watcher)
}

pub(super) struct Client {
    child: Child,
    next: u64,
    rx: Receiver<Reply>,
    reader: Option<JoinHandle<()>>,
    events: Arc<Signals>,
    stop: Arc<AtomicBool>,
    watcher: Option<RecommendedWatcher>,
    broken: bool,
    session_supported: bool,
    ready_seen: u64,
    verified: bool,
    home: PathBuf,
    limits_selection: bool,
    initial_owner: Option<Owner>,
}

impl Client {
    pub fn open(root: &Path, stop: Arc<AtomicBool>, limits: bool) -> Result<Self> {
        validate_environment()?;
        let primary = env::current_dir()
            .ok()
            .and_then(|cwd| env::var_os("PATH").and_then(|path| resolve(&path, &cwd, root)));
        select_candidate(
            primary,
            limits,
            |exe| Self::open_at(exe, stop.clone(), limits),
            |client| {
                client.initial_owner = Some(client.owner()?);
                Ok(())
            },
            || {
                #[cfg(windows)]
                {
                    crate::windows::registered_codex()
                }
                #[cfg(not(windows))]
                {
                    None
                }
            },
            |a, b| {
                a.check().is_ok()
                    && b.check().is_ok()
                    && a.home
                        .canonicalize()
                        .ok()
                        .zip(b.home.canonicalize().ok())
                        .is_some_and(|(a, b)| a.as_os_str().eq_ignore_ascii_case(b.as_os_str()))
            },
        )
    }

    fn open_at(exe: &Path, stop: Arc<AtomicBool>, limits: bool) -> Result<Self> {
        let child = command(exe)?.spawn().map_err(|_| Issue::Start)?;
        let (tx, rx) = mpsc::sync_channel(2);
        let events = Arc::new(Signals::default());
        let mut client = Self {
            child,
            next: 0,
            rx,
            reader: None,
            events: events.clone(),
            stop,
            watcher: None,
            broken: false,
            session_supported: false,
            ready_seen: 0,
            verified: false,
            home: PathBuf::new(),
            limits_selection: limits,
            initial_owner: None,
        };
        let pipe = client.child.stdout.take().ok_or(Issue::Closed)?;
        let worker = thread::current();
        client.reader = Some(
            thread::Builder::new()
                .name("codex-replies".into())
                .spawn(move || {
                    let error = receive(pipe, &events, &tx, &worker)
                        .err()
                        .unwrap_or(Issue::Closed);
                    let _ = tx.try_send(Reply {
                        id: 0,
                        result: Err(error),
                    });
                    events.closed.store(true, Ordering::Release);
                    worker.unpark();
                })
                .map_err(|_| Issue::Closed)?,
        );
        let init = client.call("initialize", json!({
            "clientInfo": {"name":"toktock", "title":"TokTock", "version": env!("CARGO_PKG_VERSION")},
            "capabilities": {"experimentalApi":true, "requestAttestation":false, "explicitGatewayOauth":true}
        })).map_err(|_| Issue::Init)?;
        let home = init["codexHome"].as_str().ok_or(Issue::Identity)?;
        client.home = PathBuf::from(home);
        client.watcher =
            Some(changes(Path::new(home), client.events.clone()).ok_or(Issue::Identity)?);
        client
            .write(json!({"method":"initialized","params":{}}))
            .map_err(|_| Issue::Init)?;
        Ok(client)
    }

    fn write(&mut self, v: Value) -> Result<()> {
        let pipe = self.child.stdin.as_mut().ok_or(Issue::Closed)?;
        writeln!(pipe, "{v}")
            .and_then(|_| pipe.flush())
            .map_err(|_| Issue::Closed)
    }

    fn call(&mut self, method: &str, params: Value) -> Result<Value> {
        self.check()?;
        self.next += 1;
        self.write(json!({"id":self.next,"method":method,"params":params}))?;
        let start = Instant::now();
        loop {
            let timeout = if method == "account/read" {
                Duration::from_secs(18)
            } else {
                RPC_TIMEOUT
            };
            let Some(remaining) = timeout.checked_sub(start.elapsed()) else {
                self.broken = true;
                return Err(Issue::Timeout);
            };
            match self
                .rx
                .recv_timeout(remaining.min(Duration::from_millis(100)))
            {
                Ok(r) if r.id == self.next || r.id == 0 => {
                    if self.events.changed.load(Ordering::Acquire) {
                        return Err(Issue::Changed);
                    }
                    return r.result;
                }
                Ok(_) => {
                    self.broken = true;
                    return Err(Issue::Protocol);
                }
                Err(RecvTimeoutError::Disconnected) => return Err(Issue::Closed),
                Err(RecvTimeoutError::Timeout) => self.check()?,
            }
        }
    }

    pub fn check(&self) -> Result<()> {
        if self.events.changed.load(Ordering::Acquire) {
            Err(Issue::Changed)
        } else if self.broken
            || self.events.closed.load(Ordering::Acquire)
            || self.stop.load(Ordering::Acquire)
        {
            Err(Issue::Closed)
        } else {
            Ok(())
        }
    }

    pub fn stopping(&self) -> bool {
        self.stop.load(Ordering::Acquire)
    }

    pub fn matches_limits(&self, limits: bool) -> bool {
        self.limits_selection == limits
    }

    pub fn initial_owner(&mut self) -> Result<Owner> {
        self.check()?;
        match self.initial_owner.take() {
            Some(owner) => Ok(owner),
            None => self.owner(),
        }
    }

    pub fn notified(&self) -> bool {
        self.events.dirty.swap(false, Ordering::AcqRel)
    }

    pub fn owner(&mut self) -> Result<Owner> {
        protocol::provider(&self.call("config/read", json!({"includeLayers":false}))?)?;
        let session = match self.call(
            "accountSession/list",
            json!({"refreshWorkspaceMetadata":false}),
        ) {
            Ok(list) => Some(Owner::managed(&list)?),
            Err(Issue::Unsupported) => None,
            Err(Issue::Unavailable) => {
                // Older servers use -32600 for this method. Probe only to diagnose them.
                if let Ok(account) = self.call("account/read", json!({"refreshToken":false}))
                    && account["account"]["type"] == "chatgpt"
                    && (!self.limits_selection || account["requiresOpenaiAuth"] == true)
                    && (account.get("userId").is_none()
                        || account.get("workspaceRouting").is_none())
                {
                    return Err(if self.verified {
                        Issue::Changed
                    } else if self.limits_selection {
                        Issue::Incompatible
                    } else {
                        Issue::Unsupported
                    });
                }
                return Err(Issue::Unavailable);
            }
            Err(e) => return Err(e),
        };
        self.session_supported = session.is_some();
        let deadline = Instant::now() + Duration::from_secs(15);
        let mut attempts = 0;
        let owner = loop {
            let account = self.call("account/read", json!({"refreshToken":false}));
            match &account {
                Ok(account)
                    if !self.session_supported
                        && account["account"]["type"] == "chatgpt"
                        && (!self.limits_selection || account["requiresOpenaiAuth"] == true)
                        && (account.get("userId").is_none()
                            || account.get("workspaceRouting").is_none()) =>
                {
                    return Err(if self.verified {
                        Issue::Changed
                    } else if self.limits_selection {
                        Issue::Incompatible
                    } else {
                        Issue::Unsupported
                    });
                }
                Ok(account)
                    if !account["workspaceRouting"].is_null()
                        || account["account"]["type"] != "chatgpt" =>
                {
                    break Owner::account(account)?;
                }
                Ok(_) | Err(Issue::Network) if self.verified => return Err(Issue::Changed),
                Ok(_) | Err(Issue::Network) => (),
                Err(e) => return Err(*e),
            }
            attempts += 1;
            if attempts >= 3 || Instant::now() >= deadline {
                return Err(account.err().unwrap_or(Issue::Identity));
            }
            while self.events.routing_ready.load(Ordering::Acquire) == self.ready_seen {
                self.check()?;
                let Some(left) = deadline.checked_duration_since(Instant::now()) else {
                    return Err(account.err().unwrap_or(Issue::Identity));
                };
                thread::park_timeout(left.min(Duration::from_millis(100)));
            }
            self.ready_seen = self.events.routing_ready.load(Ordering::Acquire);
        };
        if session.as_ref().is_some_and(|s| !owner.matches_session(s)) {
            return Err(Issue::Changed);
        }
        self.check()?;
        self.verified = true;
        Ok(owner)
    }

    pub fn read(&mut self, owner: &Owner) -> Result<Snapshot> {
        let data = self.call(
            "account/rateLimits/read",
            json!({"excludeResetCreditDetails":true}),
        )?;
        let snapshot = Snapshot::read(owner, &data)?;
        if self.owner()? != *owner {
            return Err(Issue::Changed);
        }
        Ok(snapshot)
    }

    pub fn read_account(&mut self) -> Result<Usage> {
        if !self.session_supported {
            return Err(Issue::Unsupported);
        }
        Usage::read(self.call(METHOD, Value::Null)?)
    }

    pub fn session_supported(&self) -> bool {
        self.session_supported
    }
}

impl Drop for Client {
    fn drop(&mut self) {
        self.child.stdin.take();
        let until = Instant::now() + Duration::from_millis(180);
        while Instant::now() < until {
            if matches!(self.child.try_wait(), Ok(Some(_))) {
                break;
            }
            thread::sleep(Duration::from_millis(10));
        }
        if !matches!(self.child.try_wait(), Ok(Some(_))) {
            #[cfg(unix)]
            {
                use rustix::process::{Pid, Signal, kill_process_group};
                let _ = kill_process_group(Pid::from_child(&self.child), Signal::KILL);
            }
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
        if let Some(reader) = self.reader.take() {
            let _ = reader.join();
        }
    }
}
