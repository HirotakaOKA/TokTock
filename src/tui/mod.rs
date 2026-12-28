#[cfg(windows)]
mod desktop;
mod palette;

#[cfg(windows)]
pub use desktop::run as desktop;
mod render;
mod settings;
mod state;
mod worker;

use crate::{
    config::{Config, Home},
    dashboard::{Dashboard, Selection},
    db, quota, scan,
};
use anyhow::{Context, Result, bail};
use crossterm::{
    cursor::{Hide, Show},
    event::{
        self, DisableFocusChange, DisableMouseCapture, EnableFocusChange, EnableMouseCapture, Event,
    },
    execute,
    terminal::{self, EnterAlternateScreen, LeaveAlternateScreen},
};
use jiff::Timestamp;
use ratatui::{
    Terminal,
    backend::{CrosstermBackend, TestBackend},
    buffer::Buffer,
};
use state::{App, Effect};
use std::{
    io::{self, IsTerminal},
    sync::mpsc,
    thread,
    time::{Duration, Instant},
};
use unicode_width::UnicodeWidthStr;
use worker::{Command, Worker};

fn snapshot(home: &Home, cfg: &Config, selection: Selection) -> Result<Dashboard> {
    let mut reader = db::reader(&home.database(cfg)?)?;
    let tx = reader.transaction()?;
    Dashboard::read(&tx, cfg, selection, Timestamp::now())
}

struct Reader {
    requests: mpsc::Sender<(u64, Config, Selection)>,
    results: mpsc::Receiver<(u64, Result<Dashboard>)>,
    latest: u64,
}

impl Reader {
    fn start(home: Home) -> Result<Self> {
        let (requests, rx) = mpsc::channel();
        let (tx, results) = mpsc::channel();
        thread::Builder::new()
            .name("dashboard".into())
            .spawn(move || {
                while let Ok(request) = rx.recv() {
                    let (version, cfg, selection) = rx.try_iter().last().unwrap_or(request);
                    if tx
                        .send((version, snapshot(&home, &cfg, selection)))
                        .is_err()
                    {
                        break;
                    }
                }
            })?;
        Ok(Self {
            requests,
            results,
            latest: 0,
        })
    }
    fn request(&mut self, a: &mut App) {
        self.latest += 1;
        a.pending_query = self
            .requests
            .send((self.latest, a.cfg.clone(), a.selection.clone()))
            .is_ok();
        if !a.pending_query {
            a.failure = Some("Cannot load usage. Restart TokTock.".into())
        }
    }
    fn receive(&self, a: &mut App) -> bool {
        for (version, result) in self.results.try_iter() {
            if version == self.latest {
                a.pending_query = false;
                match result {
                    Ok(data) => a.data = Some(data),
                    Err(_) if !a.scanning => {
                        a.failure = Some(
                            "Cannot load usage. Run toktock doctor to check the database.".into(),
                        )
                    }
                    _ => {}
                }
                return true;
            }
        }
        false
    }
}

struct Screen {
    mouse: bool,
}
impl Screen {
    fn enter() -> Result<Self> {
        terminal::enable_raw_mode().context("Cannot open the terminal. Try toktock tui --once.")?;
        let guard = Self { mouse: false };
        execute!(io::stdout(), EnterAlternateScreen, Hide)?;
        let _ = execute!(io::stdout(), EnableFocusChange);
        Ok(guard)
    }
    fn listen(&mut self, enable: bool) {
        if enable == self.mouse {
            return;
        }
        if enable {
            self.mouse = execute!(io::stdout(), EnableMouseCapture).is_ok();
        } else {
            let _ = execute!(io::stdout(), DisableMouseCapture);
            self.mouse = false;
        }
    }
}
impl Drop for Screen {
    fn drop(&mut self) {
        self.listen(false);
        let _ = execute!(io::stdout(), DisableFocusChange, Show, LeaveAlternateScreen);
        let _ = terminal::disable_raw_mode();
    }
}

fn plain(buf: &Buffer) -> String {
    let mut output = String::new();
    let width = buf.area.width.max(1) as usize;
    for row in buf.content().chunks(width) {
        let mut skip = 0;
        let mut line = String::new();
        for cell in row {
            if skip > 0 {
                skip -= 1;
                continue;
            }
            line.push_str(cell.symbol());
            skip = cell.symbol().width().saturating_sub(1);
        }
        output.push_str(line.trim_end());
        output.push('\n');
    }
    output.trim_end().to_owned()
}

fn once(home: &Home, cfg: Config) -> Result<()> {
    scan::scan(home, &cfg, false)?;
    let mut app = App::new(cfg, false);
    app.data = Some(snapshot(home, &app.cfg, app.selection.clone())?);
    if app.cfg.quota.online() {
        app.quota = quota::query(home, app.cfg.quota, false);
    }
    app.cfg.ui.color = "mono".into();
    let mut terminal = Terminal::new(TestBackend::new(80, 24))?;
    terminal.draw(|frame| {
        if app.page == state::Page::Summary {
            render::draw_phase(frame, &mut app, Some(render::Phase::Done));
        } else {
            render::draw(frame, &mut app);
        }
    })?;
    println!("{}", plain(terminal.backend().buffer()));
    Ok(())
}

fn command(worker: &Worker, cmd: Command, a: &mut App) {
    if !worker.request(cmd) {
        a.failure = Some("Collection stopped. Restart TokTock.".into());
        a.saving = false;
        a.set_scanning(false);
    }
}

enum Tick {
    Idle,
    Draw,
    Quit,
}

struct Runtime {
    home: Home,
    app: App,
    reader: Reader,
    worker: Worker,
    limits: quota::Monitor,
    automatic: crate::update::Automatic,
    limit_tick: i64,
    next_refresh: Instant,
    config_only: bool,
}

impl Runtime {
    fn new(home: Home, cfg: Config, config_only: bool) -> Result<Self> {
        let mut a = App::new(cfg, config_only);
        let mut reader = Reader::start(home.clone())?;
        if home.database(&a.cfg)?.is_file() {
            reader.request(&mut a)
        }
        let worker = Worker::start(home.clone(), a.cfg.clone());
        let mut limits = quota::Monitor::new(home.clone());
        if !config_only {
            a.quota = limits.configure(a.cfg.quota);
        }

        Ok(Self {
            home,
            app: a,
            reader,
            worker,
            limits,
            config_only,
            limit_tick: Timestamp::now().as_second(),
            automatic: crate::update::Automatic::default(),
            next_refresh: Instant::now() + Duration::from_secs(60),
        })
    }

    fn wait(&self) -> Duration {
        let a = &self.app;
        Duration::from_millis(
            if a.pending_query || a.saving || a.data.is_none() && a.failure.is_none() {
                15
            } else {
                200
            },
        )
    }

    fn tick(&mut self, now: Instant) -> Tick {
        let mut repaint = false;
        let Self {
            home,
            app: a,
            reader,
            worker,
            limits,
            limit_tick,
            automatic,
            next_refresh,
            config_only,
        } = self;
        if now >= *next_refresh {
            if !a.pending_query {
                reader.request(a)
            }
            *next_refresh = now + Duration::from_secs(60);
        }
        while let Some(update) = worker.next_event() {
            match update {
                worker::Event::Started => a.set_scanning(true),
                worker::Event::Scanned(status) => {
                    a.set_scanning(false);
                    a.failure = None;
                    if status.last_scan_utc.is_some() {
                        reader.request(a)
                    }
                }
                worker::Event::Failed(message) => {
                    a.set_scanning(false);
                    a.failure = Some(message);
                }
                worker::Event::Watching(on) => a.watching = on,
                worker::Event::Saved(cfg) => {
                    let prior = a.cfg.quota;
                    let changed = prior.enabled != cfg.quota.enabled
                        || prior.account_usage != cfg.quota.account_usage
                        || prior.refresh_interval_seconds != cfg.quota.refresh_interval_seconds
                        || prior.history_days != cfg.quota.history_days
                        || prior.adaptive_forecast != cfg.quota.adaptive_forecast;
                    if matches!(a.saved(*cfg), Effect::Quit) {
                        return Tick::Quit;
                    }
                    if changed {
                        a.quota = limits.configure(a.cfg.quota);
                    }
                    if !a.cfg.update.auto_download {
                        a.update = None;
                    }
                    reader.request(a);
                }
                worker::Event::SaveFailed(message) => {
                    a.saving = false;
                    a.notice = Some(message)
                }
            }
            repaint = true;
        }
        if !*config_only && let Some(msg) = automatic.poll(home, a.cfg.update.auto_download) {
            a.update = Some(msg);
            repaint = true;
        }
        if !*config_only && a.cfg.quota.online() {
            if let Some(view) = limits.poll() {
                a.quota = view;
                repaint = true;
            }
            let second = Timestamp::now().as_second();
            if second != *limit_tick {
                repaint |= (a.focused && a.countdown_visible)
                    || a.quota.status(a.cfg.quota, second)
                        != a.quota.status(a.cfg.quota, *limit_tick)
                    || a.quota.account.status(a.cfg.quota, second)
                        != a.quota.account.status(a.cfg.quota, *limit_tick);
                *limit_tick = second;
            }
        }
        repaint |= reader.receive(a);
        let activity = a.selection.activity;
        if a.expire(now) {
            repaint = true;
            if activity != a.selection.activity {
                reader.request(a);
            }
        }

        if repaint { Tick::Draw } else { Tick::Idle }
    }

    fn input(&mut self, input: Event, motion: &render::Motion) -> Tick {
        let a = &mut self.app;
        let effect = match input {
            Event::Key(key) => a.key(key),
            Event::Mouse(mouse) => a.mouse(mouse),
            Event::FocusLost => {
                let effect = a.focus(false);
                if motion.deadline().is_some() {
                    Effect::Draw
                } else {
                    effect
                }
            }
            Event::FocusGained => a.focus(true),
            Event::Resize(..) => {
                a.touch();
                Effect::Draw
            }
            _ => Effect::None,
        };
        let Self {
            app: a,
            reader,
            worker,
            limits,
            ..
        } = self;
        match effect {
            Effect::None => return Tick::Idle,
            Effect::Quit => return Tick::Quit,
            Effect::Draw => {}
            Effect::Query => reader.request(a),
            Effect::Save(cfg) => command(worker, Command::Save(cfg), a),
            Effect::RefreshLimits => {
                if a.cfg.quota.online() {
                    a.notice = None;
                    limits.refresh();
                } else {
                    a.notice = Some("Enable Codex limits in Settings (4).".into());
                }
            }
            Effect::Scan(verify) => {
                if !a.scanning {
                    a.set_scanning(true);
                    command(worker, Command::Scan { verify }, a)
                }
            }
        }
        Tick::Draw
    }
}

pub fn run(home: Home, config_only: bool, single: bool) -> Result<()> {
    let interactive = io::stdin().is_terminal() && io::stdout().is_terminal();
    if !interactive && config_only {
        bail!("Open TokTock in an interactive terminal to edit settings.")
    }
    let cfg = home.init()?;
    if single || !interactive {
        return once(&home, cfg);
    }
    let mut screen = Screen::enter()?;
    screen.listen(true);
    let mut terminal = Terminal::new(CrosstermBackend::new(io::stdout()))?;
    let mut runtime = Runtime::new(home, cfg, config_only)?;
    let mut repaint = true;
    let mut motion = render::Motion::default();
    loop {
        let now = Instant::now();
        match runtime.tick(now) {
            Tick::Draw => repaint = true,
            Tick::Idle => {}
            Tick::Quit => return Ok(()),
        }
        if repaint {
            terminal.draw(|frame| {
                let phase = motion.intro_phase(&runtime.app, now);
                let mark = render::draw_phase(frame, &mut runtime.app, Some(phase));
                motion.sync(frame, &runtime.app, mark, now);
            })?;
            repaint = false;
        }
        if motion.tick(&mut terminal, now)? {
            repaint = true;
            continue;
        }
        let mut wait = runtime.wait();
        if let Some(due) = motion.deadline() {
            wait = wait.min(due.saturating_duration_since(Instant::now()));
        }
        if !event::poll(wait)? {
            continue;
        }
        let input = event::read()?;
        match runtime.input(input, &motion) {
            Tick::Draw => repaint = true,
            Tick::Idle => {}
            Tick::Quit => return Ok(()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use state::Page;

    fn screen(app: &mut App, w: u16, h: u16) -> String {
        let mut terminal = Terminal::new(TestBackend::new(w, h)).unwrap();
        terminal
            .draw(|frame| {
                render::draw_phase(frame, app, Some(render::Phase::Done));
            })
            .unwrap();
        let body = plain(terminal.backend().buffer());
        assert!(body.lines().all(|row| row.width() <= w as usize));
        assert!(body.lines().count() <= h as usize);
        body
    }

    fn sample_app_with_range(range: &str) -> App {
        let temp = tempfile::tempdir().unwrap();
        let home = Home::at(temp.path().to_owned()).unwrap();
        let mut cfg = Config::default();
        cfg.ui.range = range.into();
        cfg.collectors.codex.enabled = false;
        cfg.collectors.claude_code.enabled = false;
        scan::scan(&home, &cfg, false).unwrap();
        let mut app = App::new(cfg, false);
        app.data = Some(snapshot(&home, &app.cfg, app.selection.clone()).unwrap());
        app
    }

    fn sample_app() -> App {
        sample_app_with_range("today")
    }

    #[test]
    fn overview_keeps_model_ranking_when_breakdown_group_changes() {
        let mut app = sample_app();
        app.page = Page::Summary;
        app.selection.by = crate::aggregate::Group::Provider;
        let dashboard = app.data.as_mut().unwrap();
        dashboard.selection.by = crate::aggregate::Group::Provider;
        dashboard.ranking = vec![crate::aggregate::Row {
            name: "codex".into(),
            total: 80,
            share: 1.0,
            is_other: false,
        }];
        let body = screen(&mut app, 96, 30);
        assert!(body.contains("Today by model"), "{body}");
        assert!(!body.contains("Today by provider"), "{body}");
    }

    #[test]
    fn provider_agent_and_project_breakdowns_return_to_model_overview_and_trend() {
        use crate::aggregate::{Group, Row};
        use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

        let mut app = sample_app_with_range("24h");
        app.page = Page::Models;
        let dashboard = app.data.as_mut().unwrap();
        dashboard.trend.total = 100;
        dashboard.trend.events = 2;
        dashboard.model_ranking = [("model-a", 80, 0.8), ("model-b", 20, 0.2)]
            .into_iter()
            .map(|(name, total, share)| Row {
                name: name.into(),
                total,
                share,
                is_other: false,
            })
            .collect();
        for (index, total) in [(5, 80), (22, 20)] {
            dashboard.series[index].total = total;
            dashboard.series[index].events = 1;
        }
        dashboard.model_series = vec![vec![0, 0]; dashboard.series.len()];
        dashboard.model_series[5] = vec![80, 0];
        dashboard.model_series[22] = vec![0, 20];

        for (group, group_name, row_name) in [
            (Group::Provider, "provider", "codex"),
            (Group::Agent, "agent", "root"),
            (
                Group::Project,
                "project",
                "0123456789abcdef0123456789abcdef",
            ),
        ] {
            if app.page != Page::Models {
                assert!(matches!(
                    app.key(KeyEvent::new(KeyCode::Char('3'), KeyModifiers::NONE)),
                    Effect::Draw
                ));
            }
            assert!(matches!(
                app.key(KeyEvent::new(KeyCode::Char('b'), KeyModifiers::NONE)),
                Effect::Query
            ));
            assert_eq!(app.selection.by, group);
            let dashboard = app.data.as_mut().unwrap();
            dashboard.selection.by = group;
            dashboard.ranking = vec![Row {
                name: row_name.into(),
                total: 100,
                share: 1.0,
                is_other: false,
            }];

            let grouped = screen(&mut app, 96, 30);
            assert!(
                grouped.contains(&format!("24h by {group_name}")),
                "{grouped}"
            );
            assert!(grouped.contains(row_name), "{grouped}");

            assert!(matches!(
                app.key(KeyEvent::new(KeyCode::Char('2'), KeyModifiers::NONE)),
                Effect::Draw
            ));
            let trend = screen(&mut app, 96, 30);
            assert!(trend.contains("Range 24h"), "{trend}");
            assert!(trend.contains("100 tokens"), "{trend}");

            assert!(matches!(
                app.key(KeyEvent::new(KeyCode::Char('1'), KeyModifiers::NONE)),
                Effect::Draw
            ));
            let overview = screen(&mut app, 96, 30);
            assert!(overview.contains("24h by model"), "{overview}");
            assert!(
                !overview.contains(&format!("24h by {group_name}")),
                "{overview}"
            );
            assert!(overview.contains("model-a"), "{overview}");
        }
    }

    fn usage_fixture(
        rows: &[(&str, &str, &str, i64)],
    ) -> (tempfile::TempDir, rusqlite::Connection, App) {
        let dir = tempfile::tempdir().unwrap();
        let home = Home::at(dir.path().to_owned()).unwrap();
        let mut cfg = home.init().unwrap();
        cfg.general.timezone = "UTC".parse().unwrap();
        cfg.ui.range = "today".into();
        let db = db::writer(&home.database(&cfg).unwrap()).unwrap();
        db.execute_batch(
            "INSERT INTO sources(id,path_key,root_key,provider)
            VALUES(1,'a','root','codex'),(2,'b','root','claude_code')",
        )
        .unwrap();
        for (i, &(at, provider, model, total)) in rows.iter().enumerate() {
            db.execute(
                "INSERT INTO records(source_id,ordinal,provider,event_key,session_key,agent,
                time_ms,model,input_uncached,cache_read,cache_write,output,reasoning,
                quality,kind,finalized,epoch,revision,chosen)
                VALUES(CASE ?2 WHEN 'codex' THEN 1 ELSE 2 END,?1,?2,printf('%032x',?1),'fixture',
                'root',?3,?4,?5,0,0,0,0,'confirmed','record',1,1,'fixture',1)",
                (
                    i,
                    provider,
                    at.parse::<Timestamp>().unwrap().as_millisecond(),
                    model,
                    total,
                ),
            )
            .unwrap();
        }
        let mut app = App::new(cfg, false);
        app.page = Page::Summary;
        (dir, db, app)
    }

    #[test]
    fn rapid_range_changes_keep_filtered_results_after_late_reply_and_compact_restore() {
        use crate::domain::Provider;
        use crossterm::event::{KeyCode::*, KeyEvent, KeyModifiers};
        let now: Timestamp = "2026-12-26T12:00:00Z".parse().unwrap();
        let (_dir, db, mut app) = usage_fixture(&[
            ("2026-12-25T18:00:00Z", "codex", "model-a", 456),
            ("2026-12-26T01:00:00Z", "codex", "model-a", 123),
            ("2026-12-26T01:00:00Z", "codex", "model-b", 789),
            ("2026-12-26T01:00:00Z", "claude_code", "model-a", 918),
        ]);
        let key = |app: &mut App, code| app.key(KeyEvent::new(code, KeyModifiers::NONE));
        for mode in [
            quota::Status::Unavailable,
            quota::Status::Available,
            quota::Status::Error,
        ] {
            app.cfg.quota.enabled = mode != quota::Status::Unavailable;
            app.cfg.quota.account_usage = app.cfg.quota.enabled;
            app.quota = match mode {
                quota::Status::Available => {
                    let mut view = quota::View::default();
                    view.weekly = Some(quota::Window {
                        used_percent: Some(37),
                        ..Default::default()
                    });
                    view.captured_at = Some(Timestamp::now().as_second());
                    view.account.captured_at = view.captured_at;
                    view.account.usage = Some(
                        serde_json::from_value(serde_json::json!({
                            "summary": {"lifetime_tokens": 987654}
                        }))
                        .unwrap(),
                    );
                    view
                }
                quota::Status::Error => quota::View::network_error(),
                _ => quota::View::default(),
            };
            let online = app.quota.clone();
            assert_eq!(
                online.status(app.cfg.quota, Timestamp::now().as_second()),
                mode
            );
            app.selection = Selection::new(&app.cfg);
            let old = Dashboard::read(&db, &app.cfg, app.selection.clone(), now).unwrap();
            assert_eq!(old.trend.total, 1830);
            app.selection.provider = Some(Provider::Codex);
            app.selection.model = Some("model-a".into());
            let activity = |a: &App| {
                let mut selected = a.selection.clone();
                selected.activity = true;
                Dashboard::read(&db, &a.cfg, selected, now)
                    .unwrap()
                    .activity_days
            };
            let daily = activity(&app);
            assert_eq!(daily.iter().map(|b| b.total).sum::<i64>(), 579);
            let (requests, rx) = mpsc::channel();
            let (tx, results) = mpsc::channel();
            let mut reader = Reader {
                requests,
                results,
                latest: 0,
            };
            for code in [Right, Right, Left, Left, Down] {
                assert!(matches!(key(&mut app, code), Effect::Query));
                reader.request(&mut app);
            }
            let (version, cfg, requested) = rx.try_iter().last().unwrap();
            assert_eq!(version, 5);
            assert_eq!(requested.range.label(), "24h");
            let latest = Dashboard::read(&db, &cfg, requested, now).unwrap();
            assert_eq!(
                (
                    latest.summary.today.total,
                    latest.summary.week.total,
                    latest.summary.month.total
                ),
                (123, 579, 579)
            );
            tx.send((version, Ok(latest))).unwrap();
            assert!(reader.receive(&mut app));
            let assert_views = |app: &mut App| {
                for code in [Char('1'), Esc, Enter, Char('2'), Char('3'), Char('1')] {
                    assert!(matches!(key(app, code), Effect::Draw));
                    let d = app.data.as_ref().unwrap();
                    assert_eq!(d.selection, app.selection);
                    assert_eq!(d.trend.total, 579);
                    let compact = app.page == Page::Compact;
                    let body = if compact {
                        screen(app, 76, 5)
                    } else {
                        screen(app, 120, 48)
                    };
                    assert!(body.contains("24h") && body.contains("579"), "{body}");
                    if compact {
                        assert!(body.contains("model-a") && body.contains("100%"), "{body}");
                    }
                    assert_eq!(app.quota, online);
                }
            };
            assert_views(&mut app);
            tx.send((1, Ok(old))).unwrap();
            assert!(!reader.receive(&mut app));
            assert_views(&mut app);
            assert_eq!(activity(&app), daily);
        }
    }

    #[test]
    fn esc_compact_shows_real_top_three_over_the_full_total_even_at_narrow_widths() {
        use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
        let at = "2026-12-26T12:00:00Z";
        for count in [0, 1, 2, 3, 4, 5, 18] {
            let names = ["Other", "Beta", "Gamma", "Delta", "Echo"];
            let totals = [40, 30, 15, 10, 5];
            let models: Vec<_> = (0..count)
                .map(|i| {
                    names
                        .get(i)
                        .map_or_else(|| format!("extra{i}"), |s| s.to_string())
                })
                .collect();
            let rows: Vec<_> = models
                .iter()
                .enumerate()
                .map(|(i, model)| {
                    (
                        at,
                        "codex",
                        model.as_str(),
                        totals.get(i).copied().unwrap_or(0),
                    )
                })
                .collect();
            let (_dir, db, mut app) = usage_fixture(&rows);
            let data =
                Dashboard::read(&db, &app.cfg, app.selection.clone(), at.parse().unwrap()).unwrap();
            if count > 16 {
                assert_eq!(data.model_ranking.len(), 17);
                assert!(data.model_ranking[16].is_other);
                for limit in [1, 5, 16, 50] {
                    let mut cfg = app.cfg.clone();
                    cfg.ui.max_models = limit;
                    let result =
                        Dashboard::read(&db, &cfg, app.selection.clone(), at.parse().unwrap())
                            .unwrap();
                    assert_eq!(
                        serde_json::json!(result.model_ranking),
                        serde_json::json!(data.model_ranking)
                    );
                    assert_eq!(result.model_series, data.model_series);
                    assert_eq!(
                        result.ranking.len(),
                        limit.min(count) + usize::from(limit < count)
                    );
                    for (i, row) in result.ranking.iter().enumerate() {
                        let rest = i == limit;
                        let value = if rest {
                            totals.iter().skip(i).sum()
                        } else {
                            totals.get(i).copied().unwrap_or(0)
                        };
                        assert_eq!(row.is_other, rest);
                        assert_eq!(row.total, value);
                        assert_eq!(row.share, value as f64 / 100.);
                    }
                }
            }
            app.data = Some(data);
            app.key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE));
            assert_eq!(app.page, Page::Compact);
            for (w, h) in [(30, 8), (76, 5)] {
                let body = screen(&mut app, w, h);
                let denominator: i64 = totals.iter().take(count).sum();
                if count == 0 {
                    assert!(body.contains("No data"), "{body}");
                }
                for (i, name) in names.iter().enumerate() {
                    let visible = i < count.min(3);
                    assert_eq!(body.matches(name).count(), usize::from(visible), "{body}");
                    if visible {
                        let share = format!("{:.0}%", totals[i] as f64 * 100. / denominator as f64);
                        let row = body.lines().find(|line| line.contains(name)).unwrap();
                        assert!(row.split_once(name).unwrap().1.contains(&share), "{body}");
                    }
                }
                assert!(!body.contains("extra"), "{body}");
            }
        }
    }

    #[test]
    fn reader_ignores_old_range_and_filter_responses() {
        use crate::{
            config::Home,
            dashboard::{Dashboard, Range, Selection},
            domain::Provider,
        };
        use std::sync::mpsc;

        let dir = tempfile::tempdir().unwrap();
        let home = Home::at(dir.path().to_owned()).unwrap();
        let cfg = home.init().unwrap();
        let db = crate::db::writer(&home.database(&cfg).unwrap()).unwrap();
        let now = "2026-12-26T12:00:00Z".parse().unwrap();
        let old = Dashboard::read(&db, &cfg, Selection::new(&cfg), now).unwrap();
        let mut latest_selection = Selection::new(&cfg);
        latest_selection.range = Range::Preset(
            crate::config::Ui::RANGES
                .iter()
                .position(|&range| range == "24h")
                .unwrap(),
        );
        latest_selection.provider = Some(Provider::Codex);
        latest_selection.model = Some("model-a".into());
        let latest = Dashboard::read(&db, &cfg, latest_selection.clone(), now).unwrap();
        let (requests, _pending_requests) = mpsc::channel();
        let (results_tx, results) = mpsc::channel();
        let reader = Reader {
            requests,
            results,
            latest: 2,
        };
        let mut app = App::new(cfg, false);
        app.selection = latest_selection;
        app.pending_query = true;

        results_tx.send((1, Ok(old))).unwrap();
        assert!(!reader.receive(&mut app));
        assert!(app.pending_query);
        assert!(app.data.is_none());

        results_tx.send((2, Ok(latest))).unwrap();
        assert!(reader.receive(&mut app));
        assert!(!app.pending_query);
        assert_eq!(app.data.as_ref().unwrap().selection, app.selection);
    }

    #[test]
    fn overview_intro_fades_in_place_then_reclaims_the_logo_once() {
        let mut app = sample_app_with_range("7d");
        app.desktop_colors = true;
        app.cfg.ui.color = "truecolor".into();
        if !palette::Palette::with_native_color(&app.cfg.ui, true).can_animate() {
            return;
        }
        let mut motion = render::Motion::default();
        let mut terminal = Terminal::new(TestBackend::new(96, 26)).unwrap();
        let now = Instant::now();
        let draw = |terminal: &mut Terminal<TestBackend>,
                    app: &mut App,
                    motion: &mut render::Motion,
                    at| {
            terminal
                .draw(|frame| {
                    let phase = motion.intro_phase(app, at);
                    let mark = render::draw_phase(frame, app, Some(phase));
                    motion.sync(frame, app, mark, at);
                })
                .unwrap();
            plain(terminal.backend().buffer())
        };
        draw(&mut terminal, &mut app, &mut motion, now);
        app.page = Page::Summary;
        let entered = now + Duration::from_secs(4);
        let opening = draw(&mut terminal, &mut app, &mut motion, entered);
        let row = |screen: &str| {
            screen
                .lines()
                .position(|line| line.contains("Range 7 days"))
                .unwrap()
        };
        let middle = draw(
            &mut terminal,
            &mut app,
            &mut motion,
            entered + Duration::from_millis(3350),
        );
        assert_eq!(row(&middle), row(&opening));
        assert_eq!(
            middle.lines().take(row(&middle)).collect::<Vec<_>>(),
            opening.lines().take(row(&opening)).collect::<Vec<_>>()
        );
        let last = draw(
            &mut terminal,
            &mut app,
            &mut motion,
            entered + Duration::from_millis(3699),
        );
        assert_eq!(row(&last), row(&opening));
        assert!(
            !last
                .lines()
                .skip(3)
                .take(5)
                .any(|s| s.contains(['▀', '▄', '█']))
        );
        let settled_at = entered + Duration::from_secs(4);
        let settled = draw(&mut terminal, &mut app, &mut motion, settled_at);
        assert_eq!(row(&opening) - row(&settled), 5);
        assert!(motion.deadline().is_none());
        let cells = terminal.backend().buffer();
        assert!(
            !(2..=6).any(|y| (88..=93).any(|x| matches!(cells[(x, y)].symbol(), "▀" | "▄" | "█")))
        );

        app.page = Page::Trend;
        draw(&mut terminal, &mut app, &mut motion, settled_at);
        app.page = Page::Summary;
        let reopened = draw(&mut terminal, &mut app, &mut motion, settled_at);
        assert_eq!(row(&reopened), row(&settled));
    }

    #[test]
    fn overview_skips_intro_without_a_residual_mark_at_low_color_depths() {
        for color in ["16", "mono"] {
            let mut app = sample_app_with_range("7d");
            app.page = Page::Summary;
            app.cfg.ui.color = color.into();
            let mut motion = render::Motion::default();
            let mut terminal = Terminal::new(TestBackend::new(96, 26)).unwrap();
            let now = Instant::now();
            terminal
                .draw(|frame| {
                    let phase = motion.intro_phase(&app, now);
                    let mark = render::draw_phase(frame, &mut app, Some(phase));
                    assert!(mark.is_none());
                    motion.sync(frame, &app, mark, now);
                })
                .unwrap();
            assert!(motion.deadline().is_none(), "{color}");
            let buffer = terminal.backend().buffer();
            assert!(plain(buffer).contains("Range 7 days"), "{color}");
            assert!(
                !(1..=6).any(|y| (88..=93).any(|x| buffer[(x, y)].symbol() == "#")),
                "unexpected residual logo in {color}"
            );
        }
    }

    #[test]
    fn account_arrows_and_unrelated_preferences_preserve_local_range() {
        use crossterm::event::{KeyCode::*, KeyEvent, KeyModifiers};
        let mut a = sample_app_with_range("today");
        let press = |a: &mut App, c| a.key(KeyEvent::new(c, KeyModifiers::NONE));
        for key in [Char('1'), Down, Right, Char('2'), Char('a')] {
            press(&mut a, key);
        }
        assert!(a.trend_account);
        let before = a.selection.clone();
        for key in [Left, Right, Char('['), Char(']')] {
            assert!(matches!(press(&mut a, key), state::Effect::None));
            assert_eq!(a.selection, before);
        }
        press(&mut a, Char('4'));
        let previous = a.data.take();
        let mut cfg = a.cfg.clone();
        cfg.ui.color = "mono".into();
        a.saved(cfg);
        assert_eq!(a.selection, before);
        press(&mut a, Left);
        assert_eq!(a.selection.range.label(), "24h");
        a.data = previous;
        a.data.as_mut().unwrap().models = vec!["stale".into()];
        press(&mut a, Char('p'));
        press(&mut a, Char('m'));
        assert!(a.selection.model.is_none());
    }

    #[test]
    fn small_trend_and_item_details_retain_tiny_layers_and_long_names() {
        use crossterm::event::{KeyCode::*, KeyEvent, KeyModifiers};
        let mut a = sample_app_with_range("24h");
        let press = |a: &mut App, c| a.key(KeyEvent::new(c, KeyModifiers::NONE));
        let d = a.data.as_mut().unwrap();
        let name = "very-long-name-".repeat(6) + "tail";
        d.model_ranking = vec![crate::aggregate::Row {
            name: name.clone(),
            total: 1,
            share: 1.,
            is_other: false,
        }];
        d.ranking = d.model_ranking.clone();
        d.ranking.push(crate::aggregate::Row {
            name: "Second".into(),
            total: 1,
            share: 0.5,
            is_other: false,
        });
        d.model_series = vec![vec![1]; d.series.len()];
        press(&mut a, Char('2'));
        let selected = screen(&mut a, 76, 5);
        assert!(
            selected.contains("> ") && selected.contains("events"),
            "{selected}"
        );
        press(&mut a, Char('i'));
        let detail = screen(&mut a, 40, 12);
        assert!(
            detail.contains("1  very") && detail.contains("tail"),
            "{detail}"
        );
        press(&mut a, Char('3'));
        press(&mut a, Down);
        assert!(screen(&mut a, 76, 5).contains("Second"));
        press(&mut a, Char('i'));
        assert!(screen(&mut a, 76, 5).contains("Second"));
        press(&mut a, Char('i'));
        press(&mut a, End);
        press(&mut a, Char('1'));
        press(&mut a, Char('3'));
        assert_eq!((a.scroll, a.model_cursor), (0, 0));
        press(&mut a, Char('i'));
        assert!(screen(&mut a, 40, 12).contains("tail"));
    }

    #[test]
    fn overview_v_is_a_local_redraw_and_scroll_survives_pending_breakdown() {
        use crossterm::event::{KeyCode::*, KeyEvent, KeyEventKind, KeyModifiers as M};
        let mut a = sample_app();
        a.page = Page::Summary;
        let initial = a.selection.clone();
        let data = a.data.as_ref().unwrap() as *const _;
        assert!(!a.legend_below);
        for (ch, mods) in [('v', M::NONE), ('V', M::SHIFT), ('V', M::NONE)] {
            let before = a.legend_below;
            assert!(matches!(
                a.key(KeyEvent::new(Char(ch), mods)),
                state::Effect::Draw
            ));
            assert_ne!(a.legend_below, before);
            assert_eq!(a.selection, initial);
            assert_eq!(data, a.data.as_ref().unwrap() as *const _);
        }
        for mods in [M::ALT, M::CONTROL, M::SUPER] {
            a.key(KeyEvent::new(Char('v'), mods));
        }
        a.key(KeyEvent::new_with_kind(
            Char('v'),
            M::NONE,
            KeyEventKind::Repeat,
        ));
        assert!(a.legend_below);
        a.key(KeyEvent::new(Char('3'), M::NONE));
        a.key(KeyEvent::new(Char('v'), M::NONE));
        assert!(a.legend_below);
        a.key(KeyEvent::new(Down, M::NONE));
        a.key(KeyEvent::new(Right, M::NONE));
        assert!(screen(&mut a, 44, 8).contains("Updating"));
        assert_eq!(a.scroll, 1);
        a.failure = Some("failed".into());
        assert!(screen(&mut a, 44, 8).contains("Cannot load"));
        assert_eq!(a.scroll, 1);
        a.failure = None;
        a.data.as_mut().unwrap().selection = a.selection.clone();
        screen(&mut a, 44, 8);
        assert_eq!(a.scroll, 1);
    }

    #[test]
    fn scan_keeps_display_stable_and_refresh_is_keyboard_only() {
        use crossterm::event::{
            KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEvent, MouseEventKind,
        };
        let mut app = sample_app();
        app.page = Page::Summary;
        app.cfg.quota.enabled = true;
        for width in [56, 96, 120] {
            for border in ["ascii", "rounded"] {
                app.cfg.ui.border = border.into();
                let mut term = Terminal::new(TestBackend::new(width, 32)).unwrap();
                app.set_scanning(false);
                term.draw(|f| {
                    render::draw(f, &mut app);
                })
                .unwrap();
                let before = plain(term.backend().buffer());
                app.set_scanning(true);
                term.draw(|f| {
                    render::draw(f, &mut app);
                })
                .unwrap();
                let after = plain(term.backend().buffer());
                assert_eq!(before, after);
                assert!(!after.contains("l Refresh") && !after.contains("! d Issues"));
                for column in 1..width - 1 {
                    assert!(matches!(
                        app.mouse(MouseEvent {
                            kind: MouseEventKind::Down(MouseButton::Left),
                            column,
                            row: 0,
                            modifiers: KeyModifiers::NONE
                        }),
                        state::Effect::None
                    ));
                }
            }
        }
        assert!(matches!(
            app.key(KeyEvent::new(KeyCode::Char('l'), KeyModifiers::NONE)),
            state::Effect::RefreshLimits
        ));
        app.key(KeyEvent::new(KeyCode::Char('d'), KeyModifiers::NONE));
        assert_eq!(app.page, Page::Diagnostics);
    }

    #[test]
    fn periods_and_percentages_take_priority_over_art_and_long_names() {
        let mut app = sample_app();
        app.cfg.ui.units = "exact".into();
        let d = app.data.as_mut().unwrap();
        d.summary.today.total = 12345;
        d.summary.week.total = 100000;
        d.summary.month.total = 345678;
        d.trend.total = 100000;
        d.model_ranking = [
            ("日本語の長いモデル名-large", 68000),
            ("日本語の長いモデル名-fast", 31990),
            ("small", 10),
        ]
        .into_iter()
        .map(|(name, total)| crate::aggregate::Row {
            name: name.into(),
            total,
            share: total as f64 / 100000.,
            is_other: false,
        })
        .collect();
        d.ranking = d.model_ranking.clone();
        for (w, h) in [
            (76, 5),
            (47, 5),
            (30, 8),
            (19, 8),
            (35, 4),
            (84, 24),
            (76, 24),
        ] {
            app.page = if h == 24 {
                Page::Summary
            } else {
                Page::Compact
            };
            let body = screen(&mut app, w, h);
            for expected in ["TokTock", "12345", "100000", "345678", "68%", "32%", "<1%"] {
                assert!(
                    body.contains(expected),
                    "{w}x{h} missing {expected}\n{body}"
                );
            }
            if h == 24 {
                assert!(body.contains("Trend") && body.contains("Quality"), "{body}");
            } else {
                assert!(
                    body.contains(if w == 19 {
                        "Enter View"
                    } else {
                        "Enter Details"
                    }) && body.contains("q Quit"),
                    "{body}"
                );
                assert!(body.contains("ge") && body.contains("st"), "{body}");
            }
        }
        app.page = Page::Compact;
        app.data.as_mut().unwrap().summary.month.total = 1234567890123456;
        for (w, h) in [(30, 8), (60, 5), (76, 5)] {
            let body = screen(&mut app, w, h);
            assert!(body.contains("1234567890123456"), "{w}x{h}\n{body}");
        }
    }

    fn present(
        terminal: &mut Terminal<TestBackend>,
        motion: &mut render::Motion,
        app: &mut App,
        now: Instant,
    ) {
        terminal
            .draw(|frame| {
                let mark = render::draw(frame, app);
                motion.sync(frame, app, mark, now);
            })
            .unwrap();
    }

    fn visible_buffer(terminal: &Terminal<TestBackend>) -> Buffer {
        let mut data = terminal.backend().buffer().clone();
        for cell in &mut data.content {
            cell.set_diff_option(ratatui::buffer::CellDiffOption::None);
        }
        data
    }

    #[test]
    fn one_shot_handles_late_frames_repaints_and_quota_without_drift() {
        let mut app = sample_app();
        app.cfg.ui.color = "truecolor".into();
        if !palette::Palette::new(&app.cfg.ui).can_animate() {
            return;
        }
        app.cfg.quota.enabled = true;
        app.quota.weekly = Some(quota::Window {
            used_percent: Some(68),
            window_duration_mins: Some(10080),
            resets_at: Some(1729000000),
        });
        app.quota.captured_at = Some(1728000000);
        let at = Instant::now();
        for (page, end) in [(Page::Compact, 790), (Page::Summary, 1290)] {
            app.page = page;
            let mut terminal = Terminal::new(TestBackend::new(84, 26)).unwrap();
            let mut sparse = Terminal::new(TestBackend::new(84, 26)).unwrap();
            let (mut clock, mut late) = (render::Motion::default(), render::Motion::default());
            present(&mut terminal, &mut clock, &mut app, at);
            present(&mut sparse, &mut late, &mut app, at);
            let rest = visible_buffer(&terminal);
            let start = clock.deadline().unwrap();
            assert_eq!(start - at, Duration::from_nanos(1_000_000_000 / 24));
            for ms in [50, 90, 135, 169] {
                clock
                    .tick(&mut terminal, at + Duration::from_millis(ms))
                    .unwrap();
            }
            let now = at + Duration::from_millis(224);
            clock.tick(&mut terminal, now).unwrap();
            late.tick(&mut sparse, now).unwrap();
            assert_eq!(clock.deadline(), late.deadline());
            let moving = visible_buffer(&terminal);
            assert_eq!(visible_buffer(&sparse), moving);
            assert_ne!(moving, rest);
            present(&mut terminal, &mut clock, &mut app, now);
            assert_eq!(clock.deadline(), late.deadline());
            let end = at + Duration::from_millis(end);
            clock.tick(&mut terminal, end).unwrap();
            late.tick(&mut sparse, end + Duration::from_secs(20))
                .unwrap();
            assert_eq!(visible_buffer(&terminal), rest);
            assert_eq!(visible_buffer(&sparse), rest);
            present(&mut terminal, &mut clock, &mut app, end);
            assert!(clock.deadline().is_none() && late.deadline().is_none());
        }
    }

    #[test]
    fn interrupting_a_pulse_restores_cells_and_removes_deadlines() {
        let mut app = sample_app();
        app.cfg.ui.color = "truecolor".into();
        if !palette::Palette::new(&app.cfg.ui).can_animate() {
            return;
        }
        let mut terminal = Terminal::new(TestBackend::new(84, 26)).unwrap();
        let mut clock = render::Motion::default();
        let mut time = Instant::now();
        app.cfg.ui.logo_animation.on_start = false;
        app.cfg.ui.logo_animation.r#loop = true;
        present(&mut terminal, &mut clock, &mut app, time);
        assert!(clock.deadline().is_none());
        app.page = Page::Summary;
        present(&mut terminal, &mut clock, &mut app, time);
        let rest = visible_buffer(&terminal);
        time += Duration::from_millis(1290 * 200 + 215);
        clock.tick(&mut terminal, time).unwrap();
        assert_ne!(visible_buffer(&terminal), rest);
        let deadline = clock.deadline();
        app.cfg.ui.logo_animation.animate_unfocused = true;
        app.focus(false);
        present(&mut terminal, &mut clock, &mut app, time);
        assert_eq!(clock.deadline(), deadline);
        assert_ne!(visible_buffer(&terminal), rest);
        time += Duration::from_millis(100);
        clock.tick(&mut terminal, time).unwrap();
        assert_ne!(visible_buffer(&terminal), rest);
        app.cfg.ui.logo_animation.animate_unfocused = false;
        app.focus(false);
        present(&mut terminal, &mut clock, &mut app, time);
        assert!(clock.deadline().is_none());
        assert_eq!(visible_buffer(&terminal), rest);
        app.focus(true);
        present(&mut terminal, &mut clock, &mut app, time);
        assert!(clock.deadline().is_some());
        time += Duration::from_millis(440);
        clock.tick(&mut terminal, time).unwrap();
        app.cfg.ui.logo_animation.reduced_motion = true;
        present(&mut terminal, &mut clock, &mut app, time);
        assert!(clock.deadline().is_none());
        assert_eq!(visible_buffer(&terminal), rest);
        app.cfg.ui.logo_animation.reduced_motion = false;
        app.cfg.ui.animate_logo = false;
        present(&mut terminal, &mut clock, &mut app, time);
        assert!(clock.deadline().is_none());
        app.cfg.ui.animate_logo = true;
        present(&mut terminal, &mut clock, &mut app, time);
        time += Duration::from_millis(170);
        clock.tick(&mut terminal, time).unwrap();
        terminal.backend_mut().resize(69, 23);
        assert!(
            clock
                .tick(&mut terminal, time + Duration::from_millis(90))
                .unwrap()
        );
        present(&mut terminal, &mut clock, &mut app, time);
        assert!(clock.deadline().is_none());
        for (width, height, page, show) in [
            (70, 22, Page::Summary, false),
            (70, 23, Page::Summary, true),
            (83, 25, Page::Summary, true),
            (84, 26, Page::Trend, false),
            (59, 5, Page::Compact, false),
            (60, 5, Page::Compact, true),
            (60, 4, Page::Compact, false),
            (12, 5, Page::Compact, false),
            (84, 26, Page::Help, false),
        ] {
            app.page = page;
            terminal.backend_mut().resize(width, height);
            present(&mut terminal, &mut clock, &mut app, time);
            assert_eq!(
                clock.deadline().is_some(),
                show,
                "{page:?} {width}x{height}"
            );
        }
    }

    #[test]
    fn even_the_smallest_compact_frames_keep_amounts_or_ask_for_space() {
        let mut app = sample_app();
        let d = app.data.as_mut().unwrap();
        d.summary.today.total = 19739;
        d.summary.week.total = 1_237_209;
        d.summary.month.total = 293_125;
        for w in 12..=76 {
            for h in 3..=8 {
                let body = screen(&mut app, w, h);
                if w < 28 && h < 5 {
                    assert!(body.contains("Resize"), "{w}x{h}\n{body}");
                } else {
                    for value in ["19739", "1.24M", "293125"] {
                        assert!(body.contains(value), "{w}x{h}\n{body}");
                    }
                }
            }
        }
    }

    #[test]
    fn all_screens_stay_inside_terminal_at_each_breakpoint() {
        let mut app = sample_app();
        for page in [
            Page::Compact,
            Page::Summary,
            Page::Trend,
            Page::Models,
            Page::Diagnostics,
            Page::Demand,
            Page::Activity,
            Page::Help,
        ] {
            app.page = page;
            for (w, h) in [
                (3, 1),
                (11, 2),
                (12, 3),
                (18, 7),
                (19, 8),
                (30, 8),
                (35, 4),
                (38, 10),
                (44, 5),
                (47, 5),
                (49, 12),
                (75, 20),
                (80, 24),
                (135, 42),
            ] {
                let body = screen(&mut app, w, h);
                if page == Page::Compact && w >= 19 && h >= 5 {
                    for name in ["Today", "Week", "Month"] {
                        assert!(body.contains(name), "{w}x{h}\n{body}");
                    }
                }
            }
        }
    }
}
