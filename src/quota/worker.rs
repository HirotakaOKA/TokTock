use super::{Issue, Result, View, client::Client, store};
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
    refresh: Option<Quota>,
    mut publish: impl FnMut(View),
) -> Result<View> {
    let owner = client.owner()?;
    let cached = store::load(home, &owner).map_err(|_| Issue::Storage)?;
    client.check()?;
    let Some(cfg) = refresh else {
        return Ok(cached.unwrap_or_default());
    };
    let mut view = cached.unwrap_or_default();
    let Ok(_lock) = home.lock("data/quota.lock") else {
        // A concurrent reader owns this refresh. Keep only the verified cache
        // and do not mark the other process's in-flight update as a failure.
        view.issue = Some(Issue::Busy);
        return Ok(view);
    };
    view.fetching = true;
    publish(view.clone());
    match client.read(&owner) {
        Ok(data) => {
            client.check()?;
            store::save(
                home,
                &owner,
                &data,
                Timestamp::now().as_second(),
                cfg.history_days,
            )
            .map_err(|_| Issue::Storage)
        }
        Err(
            err @ (Issue::Network
            | Issue::Protocol
            | Issue::Unavailable
            | Issue::Unsupported
            | Issue::Timeout
            | Issue::Closed),
        ) => {
            if !client.stopping() {
                store::failure(home, &owner).map_err(|_| Issue::Storage)?;
            }
            // Do not show an old owner's values after a lost connection or an identity change.
            if matches!(err, Issue::Timeout | Issue::Closed) {
                return Err(err);
            }
            if client.owner()? != owner {
                return Err(Issue::Changed);
            }
            view.fetching = false;
            view.issue = Some(err);
            Ok(view)
        }
        Err(err) => Err(err),
    }
}

fn cycle(
    home: &Home,
    pipe: &mut Option<Client>,
    stop: &Arc<AtomicBool>,
    refresh: Option<Quota>,
    publish: impl FnMut(View),
) -> View {
    let result = (|| {
        if pipe.is_none() {
            *pipe = Some(Client::open(home.root(), stop.clone())?);
        }
        let client = pipe.as_mut().ok_or(Issue::Closed)?;
        let view = read(home, client, refresh, publish)?;
        client.check()?;
        Ok(view)
    })();
    match result {
        Ok(view) => view,
        Err(e) => {
            // Retire an interrupted exchange. A completed negative local identity check
            // can reuse the MCP pipe without ever retaining an owner's cached values.
            if refresh.is_some()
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
    if !cfg.enabled {
        return View::missing(Issue::Disabled);
    }
    cycle(
        home,
        &mut None,
        &Arc::default(),
        refresh.then_some(cfg),
        |_| {},
    )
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
            w.control.stop.store(!cfg.enabled, Ordering::Release);
            w.control.manual.store(cfg.enabled, Ordering::Release);
            w.join.thread().unpark();
        } else if cfg.enabled {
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
            fetching: cfg.enabled,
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
        if !cfg.enabled {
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
        let result = cycle(&home, &mut pipe, &control.stop, Some(cfg), publish);
        control.manual.store(false, Ordering::Release);
        if *control.settings.lock().unwrap() != Some(cfg) {
            due = Instant::now();
            continue;
        }
        let finished = Instant::now();
        if let Some(error) = result.issue
            && !(error == Issue::Unavailable && result.captured_at.is_some())
        {
            failures = failures.saturating_add(1);
            let delay = match error {
                Issue::Changed if failures == 1 => Duration::from_millis(500),
                Issue::SignedOut
                | Issue::Missing
                | Issue::Provider
                | Issue::Identity
                | Issue::Unsupported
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
                    if pipe.as_ref().is_some_and(|c| c.check().is_err()) {
                        pipe = None;
                    }
                    let value = if home.read().is_ok_and(|c| c.quota.enabled) {
                        cycle(&home, &mut pipe, &cancel, None, |_| {})
                    } else {
                        pipe = None;
                        View::missing(Issue::Disabled)
                    };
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
