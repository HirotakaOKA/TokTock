use super::{AccountView, Issue, Result, View, account, client::Client, protocol::Owner, store};
use crate::config::{Home, Quota};
use jiff::Timestamp;
use std::{
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};
use tokio::sync::{oneshot, watch};

fn read(
    home: &Home,
    client: &mut Client,
    cfg: Quota,
    refresh: bool,
    mut publish: impl FnMut(View),
) -> Result<View> {
    let owner = client.initial_owner()?;
    let mut view = if cfg.enabled {
        store::load(home, &owner, cfg)
            .map(|value| value.unwrap_or_default())
            .unwrap_or_else(|_| View::missing(Issue::Storage))
    } else {
        View::missing(Issue::Disabled)
    };
    if cfg.account_usage && !client.session_supported() {
        view.account = AccountView::missing(Issue::Unsupported);
    } else if cfg.account_usage {
        view.account =
            account::load(home, &owner).unwrap_or_else(|_| AccountView::missing(Issue::Storage));
    }
    client.check()?;
    if !refresh {
        return Ok(view);
    }
    let Ok(_lock) = home.lock("data/quota.lock") else {
        // A concurrent reader owns this refresh. Keep only the verified cache
        // and do not mark the other process's in-flight update as a failure.
        if cfg.enabled {
            view.issue = Some(Issue::Busy);
        }
        if cfg.account_usage {
            view.account.issue = Some(Issue::Busy);
        }
        return Ok(view);
    };
    view.fetching = true;
    publish(view.clone());
    let account_view = std::mem::take(&mut view.account);
    if cfg.enabled && view.issue != Some(Issue::Storage) {
        view = refresh_limits(home, client, &owner, view, cfg)?;
    }
    view.account = if cfg.account_usage && !client.session_supported() {
        AccountView::missing(Issue::Unsupported)
    } else if cfg.account_usage && account_view.issue != Some(Issue::Storage) {
        refresh_account(home, client, &owner, account_view, cfg)?
    } else {
        account_view
    };
    view.fetching = false;
    Ok(view)
}

fn refresh_limits(
    home: &Home,
    client: &mut Client,
    owner: &Owner,
    mut view: View,
    cfg: Quota,
) -> Result<View> {
    match client.read(owner) {
        Ok(data) => {
            client.check()?;
            Ok(
                store::save(home, owner, &data, Timestamp::now().as_second(), cfg)
                    .unwrap_or_else(|_| View::missing(Issue::Storage)),
            )
        }
        Err(
            err @ (Issue::Network
            | Issue::Protocol
            | Issue::Unavailable
            | Issue::Unsupported
            | Issue::Timeout
            | Issue::Closed),
        ) => {
            let persist_failed = !client.stopping() && store::failure(home, owner).is_err();
            // Do not show an old owner's values after a lost connection or an identity change.
            if matches!(err, Issue::Timeout | Issue::Closed) {
                return Err(err);
            }
            if client.owner()? != *owner {
                return Err(Issue::Changed);
            }
            view.fetching = false;
            view.issue = Some(if persist_failed { Issue::Storage } else { err });
            Ok(view)
        }
        Err(err) => Err(err),
    }
}

fn refresh_account(
    home: &Home,
    client: &mut Client,
    owner: &Owner,
    mut view: AccountView,
    cfg: Quota,
) -> Result<AccountView> {
    let result = client.read_account();
    if let Err(issue @ (Issue::Timeout | Issue::Closed | Issue::Changed)) = &result {
        if !client.stopping() && *issue != Issue::Changed {
            let _ = account::failure(home, owner);
        }
        return Err(*issue);
    }
    if client.owner()? != *owner {
        return Err(Issue::Changed);
    }
    if !client.session_supported() {
        return Ok(AccountView::missing(Issue::Unsupported));
    }
    client.check()?;
    match result {
        Ok(usage) => Ok(account::save(
            home,
            owner,
            usage,
            Timestamp::now().as_second(),
            cfg.history_days,
        )
        .unwrap_or_else(|_| AccountView::missing(Issue::Storage))),
        Err(issue) => {
            view.issue = Some(if account::failure(home, owner).is_ok() {
                issue
            } else {
                Issue::Storage
            });
            Ok(view)
        }
    }
}

fn cycle(
    home: &Home,
    pipe: &mut Option<Client>,
    stop: &Arc<AtomicBool>,
    cfg: Quota,
    refresh: bool,
    publish: impl FnMut(View),
) -> View {
    let result = (|| {
        if pipe
            .as_ref()
            .is_some_and(|client| !client.matches_limits(cfg.enabled))
        {
            *pipe = None;
        }
        if pipe.is_none() {
            *pipe = Some(Client::open(home.root(), stop.clone(), cfg.enabled)?);
        }
        let client = pipe.as_mut().ok_or(Issue::Closed)?;
        let view = read(home, client, cfg, refresh, publish)?;
        client.check()?;
        Ok(view)
    })();
    match result {
        Ok(view) => view,
        Err(e) => {
            // Retire an interrupted exchange. A completed negative local identity check
            // can reuse the MCP pipe without ever retaining an owner's cached values.
            if refresh
                || !matches!(
                    e,
                    Issue::SignedOut | Issue::Identity | Issue::Provider | Issue::Unsupported
                )
            {
                *pipe = None;
            }
            View::missing(e)
        }
    }
}

/// Single-shot CLI. A disabled configuration never starts Codex, even on manual refresh.
pub fn query(home: &Home, cfg: Quota, refresh: bool) -> View {
    if !cfg.online() {
        return View::missing(Issue::Disabled);
    }
    cycle(home, &mut None, &Arc::default(), cfg, refresh, |_| {})
}

fn retry(failures: u32) -> Duration {
    Duration::from_secs((5u64 << failures.saturating_sub(1).min(8)).min(900))
}

#[derive(Default)]
struct Control {
    settings: Mutex<Option<Quota>>,
    stop: Arc<AtomicBool>,
    manual: AtomicBool,
}

struct Worker {
    control: Arc<Control>,
    join: JoinHandle<()>,
    updates: watch::Receiver<View>,
}

impl Drop for Monitor {
    fn drop(&mut self) {
        if let Some(w) = self.worker.take() {
            *w.control.settings.lock().unwrap() = None;
            w.control.stop.store(true, Ordering::Release);
            w.join.thread().unpark();
            let _ = w.join.join();
        }
    }
}

/// The renderer only exchanges small, immutable snapshots and refresh intents.
pub struct Monitor {
    home: Home,
    worker: Option<Worker>,
}

impl Monitor {
    pub fn new(home: Home) -> Self {
        Self { home, worker: None }
    }

    pub fn configure(&mut self, cfg: Quota) -> View {
        if let Some(w) = &mut self.worker {
            w.updates.borrow_and_update();
            *w.control.settings.lock().unwrap() = Some(cfg);
            w.control.stop.store(!cfg.online(), Ordering::Release);
            w.control.manual.store(cfg.online(), Ordering::Release);
            w.join.thread().unpark();
        } else if cfg.online() {
            let control = Arc::new(Control::default());
            *control.settings.lock().unwrap() = Some(cfg);
            let (publisher, updates) = watch::channel(View {
                fetching: true,
                ..View::default()
            });
            let home = self.home.clone();
            let state = control.clone();
            let Ok(join) = thread::Builder::new()
                .name("codex-quota".into())
                .spawn(move || collect(home, state, publisher))
            else {
                return View::missing(Issue::Closed);
            };
            self.worker = Some(Worker {
                control,
                join,
                updates,
            });
        }
        View {
            fetching: cfg.online(),
            ..View::default()
        }
    }

    pub fn refresh(&self) {
        if let Some(w) = &self.worker
            && !w.updates.borrow().fetching
            && !w.control.manual.swap(true, Ordering::AcqRel)
        {
            w.join.thread().unpark();
        }
    }

    pub fn poll(&mut self) -> Option<View> {
        let w = self.worker.as_mut()?;
        w.updates
            .has_changed()
            .unwrap_or(false)
            .then(|| w.updates.borrow_and_update().clone())
    }
}

fn collect(home: Home, control: Arc<Control>, updates: watch::Sender<View>) {
    let mut failures = 0u32;
    let mut due = Instant::now();
    let mut earliest = due;
    let mut pipe: Option<Client> = None;
    let publish = |v: View| {
        updates.send_if_modified(|old| {
            if *old == v {
                return false;
            }
            *old = v;
            true
        });
    };
    loop {
        let Some(cfg) = *control.settings.lock().unwrap() else {
            return;
        };
        if !cfg.online() {
            pipe = None;
            failures = 0;
            publish(View::default());
            thread::park();
            continue;
        }
        let now = Instant::now();
        if let Some(client) = &pipe {
            if let Err(err) = client.check() {
                publish(View::missing(err));
                pipe = None;
                failures = failures.saturating_add(1);
                due = now
                    + if err == Issue::Changed {
                        Duration::from_millis(500)
                    } else {
                        retry(failures)
                    };
            } else if client.notified() && failures == 0 {
                due = due.min(earliest.max(now + Duration::from_millis(300)));
            }
        }
        if !control.manual.load(Ordering::Acquire) && now < due {
            thread::park_timeout(due - now);
            continue;
        }
        // Keep the request claimed through scope verification as well as the usage read.
        control.manual.store(true, Ordering::Release);
        let result = cycle(&home, &mut pipe, &control.stop, cfg, true, publish);
        control.manual.store(false, Ordering::Release);
        if *control.settings.lock().unwrap() != Some(cfg) {
            due = Instant::now();
            continue;
        }
        let finished = Instant::now();
        let issue = if cfg.enabled {
            result
                .issue
                .filter(|e| !(*e == Issue::Unavailable && result.captured_at.is_some()))
        } else {
            result
                .account
                .issue
                .filter(|e| !matches!(e, Issue::Unavailable | Issue::Unsupported))
        };
        if let Some(error) = issue {
            failures = failures.saturating_add(1);
            let delay = match error {
                Issue::Changed if failures == 1 => Duration::from_millis(500),
                Issue::SignedOut
                | Issue::Missing
                | Issue::Provider
                | Issue::Identity
                | Issue::Unsupported
                | Issue::Incompatible
                | Issue::Unavailable => {
                    retry(failures).max(Duration::from_secs(cfg.refresh_interval_seconds))
                }
                _ => retry(failures),
            };
            due = finished + delay;
        } else {
            failures = 0;
            due = finished + Duration::from_secs(cfg.refresh_interval_seconds);
        }
        earliest = finished + Duration::from_secs(5);
        publish(result);
    }
}

// A standalone MCP process has no trusted "last account". Reuse a local identity-only
// connection across calls, release it after an idle period and never call the usage API.
type Request = oneshot::Sender<View>;
#[derive(Default)]
pub struct Verifier {
    worker: Mutex<Option<VerifyWorker>>,
}

struct VerifyWorker {
    requests: mpsc::SyncSender<Request>,
    stop: Arc<AtomicBool>,
    join: JoinHandle<()>,
}

impl VerifyWorker {
    fn new(home: Home) -> Option<Self> {
        let (requests, inbox) = mpsc::sync_channel::<Request>(16);
        let stop = Arc::new(AtomicBool::new(false));
        let cancel = stop.clone();
        let join = thread::Builder::new()
            .name("codex-scope".into())
            .spawn(move || {
                let mut pipe: Option<Client> = None;
                loop {
                    let first = match inbox.recv_timeout(Duration::from_secs(30)) {
                        Ok(first) => first,
                        Err(mpsc::RecvTimeoutError::Timeout) => {
                            pipe = None;
                            let Ok(first) = inbox.recv() else { return };
                            first
                        }
                        Err(_) => return,
                    };
                    if cancel.load(Ordering::Acquire) {
                        return;
                    }
                    let mut batch = vec![first];
                    batch.extend(inbox.try_iter().take(15));
                    if batch.iter().all(|request| request.is_closed()) {
                        continue;
                    }
                    if pipe.as_ref().is_some_and(|c| c.check().is_err()) {
                        pipe = None;
                    }
                    let cfg = home.read().map(|c| c.quota).unwrap_or_default();
                    let mut value = if cfg.online() {
                        cycle(&home, &mut pipe, &cancel, cfg, false, |_| {})
                    } else {
                        pipe = None;
                        View::missing(Issue::Disabled)
                    };
                    if let Some(error) = pipe.as_ref().and_then(|client| client.check().err()) {
                        pipe = None;
                        value = View::missing(error);
                    }
                    for request in batch {
                        let _ = request.send(value.clone());
                    }
                }
            })
            .ok()?;
        Some(Self {
            requests,
            stop,
            join,
        })
    }
}

impl Verifier {
    pub async fn read(&self, home: &Home) -> View {
        let (reply, answered) = oneshot::channel();
        {
            let mut worker = self.worker.lock().unwrap();
            if worker.as_ref().is_none_or(|w| w.join.is_finished()) {
                *worker = VerifyWorker::new(home.clone());
            }
            let Some(w) = worker.as_ref() else {
                return View::missing(Issue::Closed);
            };
            if w.requests.try_send(reply).is_err() {
                return View::missing(Issue::Busy);
            }
        }
        answered
            .await
            .unwrap_or_else(|_| View::missing(Issue::Closed))
    }
}

impl Drop for Verifier {
    fn drop(&mut self) {
        if let Ok(slot) = self.worker.get_mut()
            && let Some(worker) = slot.take()
        {
            worker.stop.store(true, Ordering::Release);
            drop(worker.requests);
            let _ = worker.join.join();
        }
    }
}
