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
                render::draw(frame, app);
            })
            .unwrap();
        let body = plain(terminal.backend().buffer());
        assert!(body.lines().all(|row| row.width() <= w as usize));
        assert!(body.lines().count() <= h as usize);
        body
    }

    fn sample_app() -> App {
        let temp = tempfile::tempdir().unwrap();
        let home = Home::at(temp.path().to_owned()).unwrap();
        let mut cfg = Config::default();
        cfg.collectors.codex.enabled = false;
        cfg.collectors.claude_code.enabled = false;
        scan::scan(&home, &cfg, false).unwrap();
        let mut app = App::new(cfg, false);
        app.data = Some(snapshot(&home, &app.cfg, app.selection.clone()).unwrap());
        app
    }

    #[test]
    fn overview_intro_lifts_content_and_leaves_room_for_a_small_mark() {
        let mut app = sample_app();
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
        let settled_at = entered + Duration::from_secs(4);
        let settled = draw(&mut terminal, &mut app, &mut motion, settled_at);
        assert_eq!(row(&opening) - row(&settled), 5);
        assert!(motion.deadline().is_none());
        let cells = terminal.backend().buffer();
        assert!(
            (2..=6).any(|y| (88..=93).any(|x| matches!(cells[(x, y)].symbol(), "▀" | "▄" | "█")))
        );

        app.page = Page::Trend;
        draw(&mut terminal, &mut app, &mut motion, settled_at);
        app.page = Page::Summary;
        let reopened = draw(&mut terminal, &mut app, &mut motion, settled_at);
        assert_eq!(row(&reopened), row(&settled));
    }

    #[test]
    fn overview_intro_uses_a_static_mark_at_low_color_depths() {
        for color in ["16", "mono"] {
            let mut app = sample_app();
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
                (1..=6).any(|y| (88..=93).any(|x| buffer[(x, y)].symbol() == "#")),
                "missing static logo in {color}"
            );
        }
    }

    #[test]
    fn changing_scan_emoji_keeps_the_timezone_and_overview_in_place() {
        use crate::config::Ui;

        let mut app = sample_app();
        app.page = Page::Summary;
        let locate = |body: &str, needle: &str| {
            body.lines()
                .enumerate()
                .find_map(|(row, line)| {
                    line.split_once(needle)
                        .map(|(prefix, _)| (row, prefix.width()))
                })
                .unwrap_or_else(|| panic!("{needle} is missing from:\n{body}"))
        };
        let modes = [
            (None, "rounded", "Asia/Tokyo"),
            (
                Some("長いモデル名-version-with-suffix"),
                "rounded",
                "America/Argentina/Buenos_Aires",
            ),
            (None, "ascii", "Asia/Tokyo"),
        ];
        for (model, border, zone) in modes {
            app.selection.model = model.map(str::to_owned);
            app.data.as_mut().unwrap().selection = app.selection.clone();
            app.cfg.ui.border = border.into();
            app.cfg.general.timezone = zone.parse().unwrap();
            let zone_prefix = &zone[..8];
            let ascii = palette::Palette::new(&app.cfg.ui).ascii;
            for width in 22..=96 {
                app.set_scanning(false);
                app.failure = None;
                app.pending_query = false;
                let idle = screen(&mut app, width, 26);
                let expected = (locate(&idle, zone_prefix), locate(&idle, "Trend  ").0);
                for face in Ui::IDLE_EMOJI.into_iter().chain(["☺", "👩‍💻"]) {
                    app.idle_emoji = face.into();
                    let body = screen(&mut app, width, 26);
                    assert_eq!(
                        (locate(&body, zone_prefix), locate(&body, "Trend  ").0),
                        expected,
                        "{width} columns, {zone}, {face}"
                    );
                    if width == 96 {
                        assert!(body.contains(if ascii { ":)" } else { face }));
                    }
                }
                app.set_scanning(true);
                for face in [Ui::SCAN_EMOJI, "☺"] {
                    app.cfg.ui.scan_emoji = face.into();
                    app.pending_query = true;
                    let body = screen(&mut app, width, 26);
                    assert_eq!(
                        (locate(&body, zone_prefix), locate(&body, "Trend  ").0),
                        expected
                    );
                    assert!(!body.contains("scanning") && !body.contains("Updating"));
                    if width == 96 {
                        assert!(body.contains(if ascii { ":o" } else { face }));
                    }
                }
                app.set_scanning(false);
                app.failure = Some("Fixture scan failed".into());
                let failed = screen(&mut app, width, 26);
                assert_eq!(
                    (locate(&failed, zone_prefix), locate(&failed, "Trend  ").0),
                    expected
                );
            }
        }
    }

    #[test]
    fn idle_emoji_is_held_until_scanning_finishes_and_can_use_added_faces() {
        use crate::config::Ui;

        let mut cfg = Config::default();
        cfg.ui.extra_idle_emoji.push("🤓".into());
        fastrand::seed(42);
        let mut app = App::new(cfg, false);
        let mut seen = std::collections::HashSet::new();
        for _ in 0..128 {
            let current = app.scan_status_emoji(false).to_owned();
            seen.insert(current.clone());
            app.set_scanning(false);
            assert_eq!(app.scan_status_emoji(false), current);
            app.set_scanning(true);
            assert_eq!(app.scan_status_emoji(false), Ui::SCAN_EMOJI);
            app.set_scanning(false);
        }
        assert_eq!(
            seen,
            Ui::IDLE_EMOJI
                .into_iter()
                .chain(["🤓"])
                .map(str::to_owned)
                .collect()
        );
    }

    #[test]
    fn periods_and_percentages_take_priority_over_art_and_long_names() {
        let mut app = sample_app();
        app.cfg.ui.units = "exact".into();
        let d = app.data.as_mut().unwrap();
        d.summary.today.total = 12345;
        d.summary.week.total = 100000;
        d.summary.month.total = 345678;
        d.weekly = [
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
        d.ranking = d.weekly.clone();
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
            let target = app.quota_target;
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
            assert_eq!(target, app.quota_target);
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
