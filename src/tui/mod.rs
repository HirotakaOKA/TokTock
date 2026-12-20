mod palette;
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
    if app.cfg.quota.enabled {
        app.quota = quota::query(home, app.cfg.quota, false);
    }
    app.cfg.ui.color = "mono".into();
    let mut terminal = Terminal::new(TestBackend::new(80, 24))?;
    terminal.draw(|frame| {
        render::draw(frame, &mut app, Duration::ZERO);
    })?;
    println!("{}", plain(terminal.backend().buffer()));
    Ok(())
}

fn command(worker: &Worker, cmd: Command, a: &mut App) {
    if !worker.request(cmd) {
        a.failure = Some("Collection stopped. Restart TokTock.".into());
        a.saving = false;
        a.scanning = false;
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
    screen.listen(cfg.ui.hover_expand);
    let mut terminal = Terminal::new(CrosstermBackend::new(io::stdout()))?;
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
    let mut limit_tick = Timestamp::now().as_second();
    let mut automatic = crate::update::Automatic::default();
    let mut repaint = true;
    const FRAME_INTERVAL: Duration = Duration::from_millis(125);
    let mut elapsed = Duration::ZERO;
    let mut next_frame = None;
    let mut next_refresh = Instant::now() + Duration::from_secs(60);
    loop {
        let now = Instant::now();
        if now >= next_refresh {
            if !a.pending_query {
                reader.request(&mut a)
            }
            next_refresh = now + Duration::from_secs(60);
        }
        while let Some(update) = worker.next_event() {
            match update {
                worker::Event::Started => a.scanning = true,
                worker::Event::Scanned(status) => {
                    a.scanning = false;
                    a.failure = None;
                    if status.last_scan_utc.is_some() {
                        reader.request(&mut a)
                    }
                }
                worker::Event::Failed(message) => {
                    a.scanning = false;
                    a.failure = Some(message);
                }
                worker::Event::Watching(on) => a.watching = on,
                worker::Event::Saved(cfg) => {
                    let prior = a.cfg.quota;
                    let changed = prior.enabled != cfg.quota.enabled
                        || prior.refresh_interval_seconds != cfg.quota.refresh_interval_seconds
                        || prior.history_days != cfg.quota.history_days;
                    if matches!(a.saved(*cfg), Effect::Quit) {
                        return Ok(());
                    }
                    if changed {
                        a.quota = limits.configure(a.cfg.quota);
                    }
                    if !a.cfg.update.auto_download {
                        a.update = None;
                    }
                    screen.listen(a.cfg.ui.hover_expand);
                    reader.request(&mut a);
                }
                worker::Event::SaveFailed(message) => {
                    a.saving = false;
                    a.notice = Some(message)
                }
            }
            repaint = true;
        }
        if !config_only && let Some(msg) = automatic.poll(&home, a.cfg.update.auto_download) {
            a.update = Some(msg);
            repaint = true;
        }
        if !config_only && a.cfg.quota.enabled {
            if let Some(view) = limits.poll() {
                a.quota = view;
                repaint = true;
            }
            let second = Timestamp::now().as_second();
            if second != limit_tick {
                repaint |= (a.focused && a.countdown_visible)
                    || a.quota.status(a.cfg.quota, second)
                        != a.quota.status(a.cfg.quota, limit_tick);
                limit_tick = second;
            }
        }
        repaint |= reader.receive(&mut a);
        repaint |= a.expire(now);
        if let Some(due) = next_frame
            && now >= due
        {
            elapsed += FRAME_INTERVAL + now.duration_since(due);
            next_frame = None;
            repaint = true;
        }
        if repaint {
            let mut moving = false;
            terminal.draw(|frame| moving = render::draw(frame, &mut a, elapsed))?;
            if moving && a.focused {
                next_frame.get_or_insert(now + FRAME_INTERVAL);
            } else {
                next_frame = None;
            }
            repaint = false;
        }
        let timeout = if a.pending_query || a.saving || a.data.is_none() && a.failure.is_none() {
            15
        } else {
            200
        };
        let mut wait = Duration::from_millis(timeout);
        if let Some(due) = next_frame {
            wait = wait.min(due.saturating_duration_since(Instant::now()));
        }
        if !event::poll(wait)? {
            continue;
        }
        let effect = match event::read()? {
            Event::Key(key) => a.key(key),
            Event::Mouse(mouse) => a.mouse(mouse),
            Event::FocusLost => {
                next_frame = None;
                a.focus(false)
            }
            Event::FocusGained => a.focus(true),
            Event::Resize(..) => {
                a.touch();
                Effect::Draw
            }
            _ => Effect::None,
        };
        match effect {
            Effect::None => continue,
            Effect::Quit => return Ok(()),
            Effect::Draw => {}
            Effect::Query => reader.request(&mut a),
            Effect::Save(cfg) => command(&worker, Command::Save(cfg), &mut a),
            Effect::RefreshLimits => {
                if a.cfg.quota.enabled {
                    a.notice = None;
                    limits.refresh();
                } else {
                    a.notice = Some("Enable Codex limits in Settings (4).".into());
                }
            }
            Effect::Scan(verify) => {
                if !a.scanning {
                    a.scanning = true;
                    command(&worker, Command::Scan { verify }, &mut a)
                }
            }
        }
        repaint = true;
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
                render::draw(frame, app, Duration::ZERO);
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

    #[test]
    fn even_the_smallest_compact_frames_keep_units_or_ask_for_space() {
        let mut app = sample_app();
        let d = app.data.as_mut().unwrap();
        d.summary.today.total = 19739;
        d.summary.week.total = 237209;
        d.summary.month.total = 293125;
        for w in 12..=76 {
            for h in 3..=8 {
                let body = screen(&mut app, w, h);
                if w < 28 && h < 5 {
                    assert!(body.contains("Resize"), "{w}x{h}\n{body}");
                } else {
                    for value in ["19.74K", "237.2K", "293.1K"] {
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
