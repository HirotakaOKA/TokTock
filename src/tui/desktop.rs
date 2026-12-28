//! Win32 frontend. Runtime and Ratatui layouts live in the terminal-independent parent.
mod opacity;
mod preferences;
mod surface;

use super::{Home, Runtime, Tick, palette::Palette, render, state::Page};
use anyhow::{Context, Result, ensure};
use crossterm::event::{
    Event, KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEvent, MouseEventKind,
};
use jiff::Timestamp;
use preferences::{BackgroundEffect, Mode, Preferences, Profile};
use ratatui::{
    Terminal,
    backend::TestBackend,
    style::Style,
    text::Line,
    widgets::{Paragraph, Wrap},
};
use std::{
    cell::{Cell, RefCell},
    collections::VecDeque,
    mem::size_of,
    ptr::{null, null_mut},
    time::{Duration, Instant},
};
use surface::Surface;
use windows_sys::Win32::{
    Foundation::*,
    Graphics::Gdi::*,
    System::{Console::FreeConsole, LibraryLoader::GetModuleHandleW},
    UI::{
        HiDpi::{
            DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, GetDpiForWindow,
            SetProcessDpiAwarenessContext,
        },
        Input::KeyboardAndMouse::*,
        WindowsAndMessaging::*,
    },
};

const GLOBAL_SHOW: usize = 1;
const GLOBAL_EDIT: usize = 2;
const TITLE: &str = "TokTock Desktop";
const EX_STYLE: u32 = WS_EX_LAYERED | WS_EX_APPWINDOW;
const STYLE: u32 = WS_POPUP | WS_THICKFRAME | WS_SYSMENU | WS_MINIMIZEBOX;
const MENU_CELLS: i32 = 9;
const CLOSE_CELLS: i32 = 4;

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}

#[derive(Clone, Copy, Default)]
struct Hit {
    title: i32,
    buttons: i32,
    edge: i32,
    locked: bool,
    passive: bool,
    no_activate: bool,
}

enum Message {
    Close,
    Redraw,
    Display,
    Settings,
    Dpi(RECT),
    Focus(bool),
    Key(u16, bool, KeyModifiers),
    Mouse(u32, POINT),
    Wheel(i16, POINT),
    Hotkey(usize),
}

thread_local! {
    static INBOX: RefCell<VecDeque<Message>> = const { RefCell::new(VecDeque::new()) };
    static HIT: Cell<Hit> = Cell::new(Hit::default());
}

fn enqueue(value: Message) {
    INBOX.with_borrow_mut(|q| q.push_back(value));
}

fn words(value: LPARAM) -> POINT {
    POINT {
        x: (value as u16 as i16).into(),
        y: ((value >> 16) as u16 as i16).into(),
    }
}

fn modifiers() -> KeyModifiers {
    let mut result = KeyModifiers::NONE;
    for (key, value) in [
        (VK_CONTROL, KeyModifiers::CONTROL),
        (VK_SHIFT, KeyModifiers::SHIFT),
        (VK_MENU, KeyModifiers::ALT),
    ] {
        if unsafe { GetKeyState(i32::from(key)) } < 0 {
            result.insert(value);
        }
    }
    result
}

fn hit_test(frame: RECT, point: POINT, hit: Hit) -> i32 {
    if hit.passive {
        return HTTRANSPARENT;
    }
    let left = point.x < frame.left + hit.edge;
    let right = point.x >= frame.right - hit.edge;
    let top = point.y < frame.top + hit.edge;
    let bottom = point.y >= frame.bottom - hit.edge;
    if !hit.locked {
        match (left, right, top, bottom) {
            (true, _, true, _) => return HTTOPLEFT as i32,
            (_, true, true, _) => return HTTOPRIGHT as i32,
            (true, _, _, true) => return HTBOTTOMLEFT as i32,
            (_, true, _, true) => return HTBOTTOMRIGHT as i32,
            (true, _, _, _) => return HTLEFT as i32,
            (_, true, _, _) => return HTRIGHT as i32,
            (_, _, true, _) => return HTTOP as i32,
            (_, _, _, true) => return HTBOTTOM as i32,
            _ => {}
        }
        if point.y < frame.top + hit.title && point.x < frame.right - hit.buttons {
            return HTCAPTION as i32;
        }
    }
    HTCLIENT as i32
}

// This callback queues state changes. The main loop owns the application, so
// updates that synchronously re-enter Win32 never borrow it twice.
unsafe extern "system" fn window_proc(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match msg {
        WM_NCCALCSIZE => return 0,
        WM_NCHITTEST => {
            let mut r = RECT::default();
            unsafe {
                GetWindowRect(hwnd, &mut r);
            }
            return HIT.with(|h| hit_test(r, words(l), h.get())) as LRESULT;
        }
        WM_MOUSEACTIVATE if HIT.with(|h| h.get().no_activate) => return MA_NOACTIVATE as LRESULT,
        WM_GETMINMAXINFO => {
            if l != 0 {
                let size = unsafe { &mut *(l as *mut MINMAXINFO) };
                let dpi = unsafe { GetDpiForWindow(hwnd) }.max(96);
                size.ptMinTrackSize = POINT {
                    x: dp(300, dpi),
                    y: dp(130, dpi),
                };
                size.ptMaxTrackSize = POINT {
                    x: dp(2048, dpi).min(4096),
                    y: dp(1400, dpi).min(3072),
                };
            }
            return 0;
        }
        WM_CLOSE => enqueue(Message::Close),
        WM_DESTROY => unsafe {
            PostQuitMessage(0);
        },
        WM_SIZE => enqueue(Message::Redraw),
        WM_DISPLAYCHANGE => enqueue(Message::Display),
        WM_SETTINGCHANGE | WM_THEMECHANGED => enqueue(Message::Settings),
        WM_DPICHANGED => {
            if l != 0 {
                enqueue(Message::Dpi(unsafe { *(l as *const RECT) }));
            }
        }
        WM_SETFOCUS | WM_KILLFOCUS => enqueue(Message::Focus(msg == WM_SETFOCUS)),
        WM_HOTKEY => enqueue(Message::Hotkey(w)),
        WM_KEYDOWN | WM_CHAR => enqueue(Message::Key(w as u16, msg == WM_CHAR, modifiers())),
        WM_MOUSEMOVE | WM_LBUTTONDOWN | WM_MOUSEWHEEL => {
            let mut point = words(l);
            if msg == WM_MOUSEWHEEL {
                if unsafe { ScreenToClient(hwnd, &mut point) } != 0 {
                    enqueue(Message::Wheel((w >> 16) as u16 as i16, point));
                }
            } else {
                enqueue(Message::Mouse(msg, point));
            }
        }
        _ => return unsafe { DefWindowProcW(hwnd, msg, w, l) },
    }
    0
}

fn dp(value: i32, dpi: u32) -> i32 {
    (value * dpi as i32 + 48) / 96
}
fn dips(value: i32, dpi: u32) -> i32 {
    (value * 96 + dpi as i32 / 2) / dpi.max(1) as i32
}
fn dpi(hwnd: HWND) -> u32 {
    unsafe { GetDpiForWindow(hwnd) }.max(96)
}

fn work_area(request: RECT) -> RECT {
    let mut info = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as u32,
        ..MONITORINFO::default()
    };
    unsafe {
        let monitor = MonitorFromRect(&request, MONITOR_DEFAULTTONEAREST);
        if !monitor.is_null() && GetMonitorInfoW(monitor, &mut info) != 0 {
            return info.rcWork;
        }
    }
    RECT {
        left: 0,
        top: 0,
        right: 1024,
        bottom: 768,
    }
}

fn clamp(request: RECT, work: RECT) -> RECT {
    let width = (request.right.saturating_sub(request.left))
        .clamp(1, (work.right - work.left).clamp(1, 4096));
    let height = (request.bottom.saturating_sub(request.top))
        .clamp(1, (work.bottom - work.top).clamp(1, 3072));
    let x = request.left.clamp(work.left, work.right - width);
    let y = request.top.clamp(work.top, work.bottom - height);
    RECT {
        left: x,
        top: y,
        right: x + width,
        bottom: y + height,
    }
}

fn position(hwnd: HWND, rect: RECT) {
    let r = clamp(rect, work_area(rect));
    unsafe {
        SetWindowPos(
            hwnd,
            null_mut(),
            r.left,
            r.top,
            r.right - r.left,
            r.bottom - r.top,
            SWP_NOZORDER | SWP_NOACTIVATE,
        );
    }
}

fn restore(hwnd: HWND, p: Profile) {
    let x = if p.positioned {
        p.x.clamp(-200_000, 200_000)
    } else {
        40
    };
    let y = if p.positioned {
        p.y.clamp(-200_000, 200_000)
    } else {
        40
    };
    let target = RECT {
        left: x,
        top: y,
        right: x + 1,
        bottom: y + 1,
    };
    // Moving first lets GetDpiForWindow choose the DPI of the target monitor.
    let r = clamp(target, work_area(target));
    unsafe {
        SetWindowPos(
            hwnd,
            null_mut(),
            r.left,
            r.top,
            0,
            0,
            SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
        );
    }
    let dpi = dpi(hwnd);
    position(
        hwnd,
        RECT {
            right: x + dp(p.width, dpi),
            bottom: y + dp(p.height, dpi),
            ..target
        },
    );
    // A synchronous DPI notification during these moves describes the old
    // rectangle. The explicit profile size already accounts for the new DPI.
    INBOX.with_borrow_mut(|queue| queue.retain(|message| !matches!(message, Message::Dpi(_))));
}

fn key(code: u16, character: bool, mods: KeyModifiers, pending: &mut Option<u16>) -> Option<Event> {
    let c = if character {
        if (0xd800..=0xdbff).contains(&code) {
            *pending = Some(code);
            return None;
        }
        let ch = if let Some(first) = pending.take() {
            char::decode_utf16([first, code]).last()?.ok()?
        } else {
            char::from_u32(u32::from(code))?
        };
        if ('\u{1}'..='\u{1a}').contains(&ch) && mods.contains(KeyModifiers::CONTROL) {
            KeyCode::Char((b'a' + ch as u8 - 1) as char)
        } else if ch.is_control() {
            return None;
        } else {
            KeyCode::Char(ch)
        }
    } else {
        match code {
            VK_RETURN => KeyCode::Enter,
            VK_ESCAPE => KeyCode::Esc,
            VK_TAB if mods.contains(KeyModifiers::SHIFT) => KeyCode::BackTab,
            VK_TAB => KeyCode::Tab,
            VK_BACK => KeyCode::Backspace,
            VK_DELETE => KeyCode::Delete,
            VK_LEFT => KeyCode::Left,
            VK_RIGHT => KeyCode::Right,
            VK_UP => KeyCode::Up,
            VK_DOWN => KeyCode::Down,
            VK_PRIOR => KeyCode::PageUp,
            VK_NEXT => KeyCode::PageDown,
            VK_HOME => KeyCode::Home,
            VK_END => KeyCode::End,
            VK_F1..=VK_F12 => KeyCode::F((code - VK_F1 + 1) as u8),
            _ => return None,
        }
    };
    Some(Event::Key(KeyEvent::new(c, mods)))
}

pub(super) fn compact(app: &super::App, fields: u8, tight: bool) -> Vec<Line<'static>> {
    use crate::quota::{Arrival, Evidence};
    let p = Palette::with_native_color(&app.cfg.ui, true);
    let mut headings = Vec::new();
    let mut lines = Vec::new();
    let line = |s: String, style: Style| Line::styled(s, style);
    if !app.cfg.quota.enabled {
        return vec![line(
            "Codex limits off   •   Menu → Standard to configure".into(),
            p.muted,
        )];
    }
    let now = Timestamp::now().as_second();
    for (weekly, window) in [(true, app.quota.weekly), (false, app.quota.short_term)] {
        if (weekly && !app.cfg.ui.show_weekly_limit)
            || (!weekly && !app.cfg.ui.show_short_term_limit)
        {
            continue;
        }
        let f = app.quota.forecast(app.cfg.quota, now, weekly);
        let label = if weekly { "7d" } else { "5h" };
        let pct = |used: Option<u8>| used.map_or_else(|| "--".into(), |n| format!("{n}%"));
        let status = match f.evidence {
            Evidence::Missing => "   UNKNOWN",
            Evidence::Stale => "   STALE",
            Evidence::ResetDue => "   RESET DUE",
            _ => "",
        };
        let heading = line(
            format!(
                "{label}   {} used    {} left{status}",
                pct(f.used_percent),
                pct(f.remaining_percent)
            ),
            p.secondary,
        );
        if tight {
            headings.push(heading);
        } else {
            lines.push(heading);
        }
        let prefix = if tight {
            if weekly { "7d " } else { "5h " }
        } else {
            ""
        };
        let mut timing = Vec::new();
        if fields & 1 != 0
            && let Some(seconds) = window.and_then(|w| w.remaining_seconds(now))
        {
            timing.push(format!(
                "Reset in {:02}:{:02}:{:02}",
                seconds / 3600,
                seconds / 60 % 60,
                seconds % 60
            ));
        }
        if fields & 2 != 0 {
            timing.push(f.short.or(f.medium).map_or_else(
                || "Pace --".into(),
                |pace| format!("Pace {:.1} pp/h", pace.pp_per_hour),
            ));
        }
        if !timing.is_empty() {
            lines.push(line(format!("{prefix}{}", timing.join("  •  ")), p.base));
        }
        if fields & 4 != 0 {
            let arrival = |value| match value {
                Arrival::BeforeReset(s) => Timestamp::from_second(s).ok().map_or_else(
                    || "--".into(),
                    |t| {
                        app.cfg
                            .general
                            .timezone
                            .local(t)
                            .strftime("%m/%d %H:%M")
                            .to_string()
                    },
                ),
                Arrival::Reached => "reached".into(),
                Arrival::NotBeforeReset => "not before reset".into(),
                Arrival::Unknown => "--".into(),
            };
            lines.push(line(
                format!(
                    "{prefix}Cap {}   /   100% {}",
                    arrival(f.cap_arrival),
                    arrival(f.service_arrival)
                ),
                p.base,
            ));
        }
        if fields & 8 != 0 {
            let alert = if app.quota.ordinary_allowed == Some(false) {
                Some("Service reports usage blocked")
            } else if matches!(f.service_arrival, Arrival::BeforeReset(_)) {
                Some("Projected to reach 100%")
            } else if f.cap_reached && f.cap_percent < 100 {
                Some("Voluntary cap reached")
            } else if matches!(f.cap_arrival, Arrival::BeforeReset(_)) {
                Some("Projected to reach cap")
            } else if f.recent_acceleration {
                Some("Recent usage accelerated")
            } else {
                None
            };
            if let Some(alert) = alert {
                lines.push(line(format!("{prefix}{alert}"), p.warning));
            }
        }
    }
    headings.extend(lines);
    headings
}

struct Desktop {
    hwnd: HWND,
    opacity: Option<(Mode, opacity::Panel)>,
    opacity_attempt: Option<([u8; 3], BackgroundEffect)>,
    opacity_saved: Option<([u8; 3], BackgroundEffect)>,
    backdrop: surface::BackdropStatus,
    backdrop_may_have_glass: bool,
    backdrop_retry_at: Option<Instant>,
    backdrop_retry_reason: Option<String>,
    rt: Runtime,
    prefs: Preferences,
    terminal: Terminal<TestBackend>,
    motion: render::Motion,
    surface: Option<Surface>,
    hotkeys: bool,
    dirty: bool,
    utf16: Option<u16>,
    last_second: i64,
    hidden: bool,
    wheel: i32,
    fit_overview: bool,
    last_page: Page,
    inline_size: Option<(i32, i32)>,
    native_generation: u64,
    native_frame: Option<render::NativeFrame>,
}

fn next_backdrop_retry(
    status: &surface::BackdropStatus,
    now: Instant,
    allow_retry: bool,
) -> Option<Instant> {
    (allow_retry && status.effective.is_none()).then_some(now + Duration::from_secs(1))
}

fn backdrop_retry_due(retry_at: Option<Instant>, now: Instant) -> bool {
    retry_at.is_some_and(|retry_at| now >= retry_at)
}

fn backdrop_caption(
    requested: BackgroundEffect,
    effective: Option<BackgroundEffect>,
    message: &str,
) -> String {
    if effective == Some(requested)
        && requested == BackgroundEffect::Clear
        && message == "Clear active"
    {
        String::new()
    } else {
        format!("  |  {message}")
    }
}

fn window_caption(
    mode: Mode,
    timezone: &str,
    restore_input: bool,
    hotkeys: bool,
    requested: BackgroundEffect,
    status: &surface::BackdropStatus,
    cells: usize,
) -> String {
    let fit = |text: &str| {
        if text.chars().count() > cells {
            let mut short: String = text.chars().take(cells.saturating_sub(1)).collect();
            short.push('…');
            short
        } else {
            text.to_owned()
        }
    };
    let title = fit(&format!("{}  |  {timezone}", mode.name()));
    let message = &status.message;
    if status.effective.is_none() {
        let action = if restore_input {
            "Ctrl+Alt+F10 CLOSE"
        } else {
            "CLOSE"
        };
        let reason = if message.contains("disabled") {
            "Effects off"
        } else if message.contains("unavailable") {
            "API unavailable"
        } else {
            "Clear reset failed"
        };
        let detail = if message.chars().count() <= cells {
            message
        } else {
            reason
        };
        return format!("{action}\n{detail}");
    }
    let recovery = if restore_input {
        "Ctrl+Alt+F10"
    } else if !hotkeys {
        "Hotkeys unavailable"
    } else {
        ""
    };
    let detail = backdrop_caption(requested, status.effective, message);
    let info = if detail.is_empty() {
        recovery.to_owned()
    } else if recovery.is_empty() {
        detail.trim_start_matches("  |  ").to_owned()
    } else {
        format!("{recovery}{detail}")
    };
    if requested == BackgroundEffect::Glass
        && status.effective == Some(BackgroundEffect::Clear)
        && info.chars().count() > cells
    {
        // Keep the recovery hotkey and the reason on separate rows if needed.
        let cause = if message.contains("disabled") {
            "Effects off"
        } else if message.contains("rejected") {
            "DWM refused"
        } else if message.contains("requires Windows") {
            "Old Windows"
        } else if message.contains("setting is unavailable") {
            "Setting N/A"
        } else if message.contains("version is unavailable") {
            "Version N/A"
        } else {
            "DWM API N/A"
        };
        let first = format!("{title}  |  {recovery}");
        let first = if recovery.is_empty() {
            &title
        } else if first.chars().count() <= cells {
            &first
        } else if restore_input {
            recovery
        } else {
            "Hotkeys off"
        };
        return format!("{first}\nClear: {cause}");
    }
    if info.is_empty() {
        title
    } else {
        format!("{title}\n{}", fit(&info))
    }
}

fn backdrop_status_text(status: &surface::BackdropStatus) -> String {
    if status.effective.is_none() {
        format!("Close window to clear backdrop. {}", status.message)
    } else {
        status.message.clone()
    }
}

fn retry_backdrop_status(
    original_reason: &str,
    mut retry: surface::BackdropStatus,
) -> surface::BackdropStatus {
    retry.message = if retry.effective == Some(BackgroundEffect::Clear) {
        format!("Clear active after automatic retry; previous issue: {original_reason}")
    } else {
        format!(
            "{original_reason}; automatic Clear retry failed: {}",
            retry.message
        )
    };
    retry
}

impl Desktop {
    fn opacity_value(&self) -> ([u8; 3], BackgroundEffect) {
        let p = self.profile();
        ([p.whole, p.background, p.ink], p.effect)
    }

    fn apply_backdrop(&mut self) {
        let requested = self.profile().effect;
        self.backdrop =
            surface::apply_backdrop(self.hwnd, requested, &mut self.backdrop_may_have_glass);
        self.backdrop_retry_reason = self
            .backdrop
            .effective
            .is_none()
            .then(|| self.backdrop.message.clone());
        self.backdrop_retry_at = next_backdrop_retry(&self.backdrop, Instant::now(), true);
        self.dirty = true;
    }

    fn retry_backdrop_clear(&mut self) {
        let original_reason = self
            .backdrop_retry_reason
            .clone()
            .unwrap_or_else(|| self.backdrop.message.clone());
        let retry = surface::apply_backdrop(
            self.hwnd,
            BackgroundEffect::Clear,
            &mut self.backdrop_may_have_glass,
        );
        self.backdrop = retry_backdrop_status(&original_reason, retry);
        if self.backdrop.effective == Some(BackgroundEffect::Clear) {
            self.backdrop_retry_reason = None;
        }
        self.backdrop_retry_at = next_backdrop_retry(&self.backdrop, Instant::now(), false);
        self.dirty = true;
        if let Some((_, panel)) = &self.opacity {
            panel.status(&backdrop_status_text(&self.backdrop));
        }
    }

    fn save_opacity(&self) -> bool {
        if let Err(error) = self.prefs.save(&self.rt.home) {
            let message = wide(&format!("Cannot save desktop preferences.\n{error}"));
            let title = wide("TokTock Opacity");
            unsafe {
                MessageBoxW(
                    self.hwnd,
                    message.as_ptr(),
                    title.as_ptr(),
                    MB_OK | MB_ICONERROR,
                );
            }
            false
        } else {
            true
        }
    }

    fn close_opacity(&mut self) -> bool {
        if self.opacity.is_none() {
            return true;
        }
        let current = self.opacity_value();
        if self.opacity_saved != Some(current) && !self.save_opacity() {
            if let Some((_, panel)) = &self.opacity {
                panel.focus();
            }
            return false;
        }
        self.opacity = None;
        true
    }

    fn opacity_events(&mut self) {
        while let Some((mode, event)) = self
            .opacity
            .as_ref()
            .and_then(|(mode, panel)| panel.next_event().map(|event| (*mode, event)))
        {
            match event {
                opacity::Event::Preview([whole, background, ink]) => {
                    let profile = &mut self.prefs.profiles[mode.index()];
                    profile.whole = whole.clamp(20, 100);
                    profile.background = background.min(100);
                    profile.ink = ink.clamp(20, 100);
                    self.dirty = true;
                }
                opacity::Event::Effect(effect) => {
                    self.prefs.profiles[mode.index()].effect = effect;
                    self.apply_backdrop();
                    if let Some((_, panel)) = &self.opacity {
                        panel.status(&backdrop_status_text(&self.backdrop));
                    }
                    self.dirty = true;
                }
                opacity::Event::Commit => {
                    let current = self.opacity_value();
                    if self.opacity_attempt != Some(current) {
                        self.opacity_attempt = Some(current);
                        if self.save_opacity() {
                            self.opacity_saved = Some(current);
                        }
                    }
                }
                opacity::Event::Close => {
                    self.close_opacity();
                    break;
                }
            }
        }
    }
    fn mode(&self) -> Mode {
        self.prefs.mode
    }
    fn profile(&self) -> Profile {
        self.prefs.profile()
    }
    fn edit(&mut self) -> &mut Profile {
        &mut self.prefs.profiles[self.prefs.mode.index()]
    }

    fn apply_style(&mut self) {
        let p = self.profile();
        let overlay = self.mode() == Mode::Overlay;
        let pass = overlay && p.passive && self.hotkeys;
        let no_activate = overlay && (pass || p.no_activate && self.hotkeys);
        let mut style = EX_STYLE;
        if pass {
            style |= WS_EX_TRANSPARENT;
        }
        if no_activate {
            style |= WS_EX_NOACTIVATE;
        }
        HIT.with(|h| {
            h.set(Hit {
                passive: pass,
                no_activate,
                locked: p.locked,
                ..h.get()
            })
        });
        unsafe {
            SetWindowLongPtrW(self.hwnd, GWL_EXSTYLE, style as isize);
            SetWindowPos(
                self.hwnd,
                if p.top || overlay {
                    HWND_TOPMOST
                } else {
                    HWND_NOTOPMOST
                },
                0,
                0,
                0,
                0,
                SWP_NOSIZE | SWP_NOMOVE | SWP_NOACTIVATE | SWP_FRAMECHANGED,
            );
        }
        self.dirty = true;
    }

    fn save_rect(&mut self) {
        let mut r = RECT::default();
        if unsafe { IsIconic(self.hwnd) == 0 && GetWindowRect(self.hwnd, &mut r) != 0 }
            && r.right > r.left
            && r.bottom > r.top
        {
            let dpi = dpi(self.hwnd);
            let (width, height) = self
                .inline_size
                .unwrap_or_else(|| (dips(r.right - r.left, dpi), dips(r.bottom - r.top, dpi)));
            let current = self.edit();
            current.x = r.left;
            current.y = r.top;
            current.width = width.clamp(300, 2048);
            current.height = height.clamp(130, 1400);
            current.positioned = true;
        }
    }

    fn switch(&mut self, mode: Mode) {
        if mode == self.mode() {
            return;
        }
        if !self.close_opacity() {
            return;
        }
        self.save_rect();
        self.inline_size = None;
        self.prefs.mode = mode;
        restore(self.hwnd, self.profile());
        self.fit_overview = mode == Mode::Standard;
        self.apply_style();
        self.apply_backdrop();
        self.motion.reset();
        if mode == Mode::Standard && self.rt.app.page == Page::Compact {
            self.runtime_input(Event::Key(KeyEvent::new(
                KeyCode::Char('1'),
                KeyModifiers::NONE,
            )));
        }
        self.last_page = self.rt.app.page;
    }

    fn runtime_input(&mut self, event: Event) -> bool {
        match self.rt.input(event, &self.motion) {
            Tick::Quit => return false,
            Tick::Draw => self.dirty = true,
            Tick::Idle => {}
        }
        true
    }

    fn visibility(&mut self) {
        if !self.close_opacity() {
            return;
        }
        self.hidden = !self.hidden;
        if !self.hidden {
            self.dirty = true;
        }
        unsafe {
            ShowWindow(
                self.hwnd,
                if self.hidden {
                    SW_HIDE
                } else if self.mode() == Mode::Overlay {
                    SW_SHOWNOACTIVATE
                } else {
                    SW_SHOW
                },
            );
        }
    }

    fn toggle_overlay_input(&mut self) {
        if self.mode() != Mode::Overlay || !self.hotkeys {
            return;
        }
        let p = self.edit();
        let rescue = p.passive || p.no_activate;
        p.passive = !rescue;
        if rescue {
            p.no_activate = false;
        }
        self.apply_style();
        if rescue {
            if self.hidden {
                self.visibility();
            }
            unsafe {
                SetForegroundWindow(self.hwnd);
            }
        }
    }

    fn menu(&mut self) -> Result<bool> {
        let p = self.profile();
        let mode = self.mode();
        let menu = unsafe { CreatePopupMenu() };
        ensure!(!menu.is_null(), "Cannot open desktop options.");
        let caption = |label: &str, on| format!("{}  {label}", if on { "[x]" } else { "[ ]" });
        let mut entries = vec![
            (1, caption("Standard", mode == Mode::Standard), true),
            (2, caption("Compact", mode == Mode::Compact), true),
            (
                3,
                caption("Overlay (always on top)", mode == Mode::Overlay),
                true,
            ),
            (
                4,
                caption("Always on top", p.top || mode == Mode::Overlay),
                mode != Mode::Overlay,
            ),
            (5, caption("Lock position and size", p.locked), true),
            (
                6,
                caption("Click through   Ctrl+Alt+F10", p.passive),
                mode == Mode::Overlay && self.hotkeys,
            ),
            (
                7,
                caption("Do not activate on click", p.no_activate),
                mode == Mode::Overlay && self.hotkeys,
            ),
            (8, format!("Increase font   ({} pt)", p.font), p.font < 24),
            (9, format!("Decrease font   ({} pt)", p.font), p.font > 8),
            (10, "Opacity…".into(), true),
            (
                20,
                caption("Compact: reset countdown", p.compact_fields & 1 != 0),
                mode != Mode::Standard,
            ),
            (
                21,
                caption("Compact: pace", p.compact_fields & 2 != 0),
                mode != Mode::Standard,
            ),
            (
                22,
                caption("Compact: predicted arrival", p.compact_fields & 4 != 0),
                mode != Mode::Standard,
            ),
            (
                23,
                caption("Compact: demand alerts", p.compact_fields & 8 != 0),
                mode != Mode::Standard,
            ),
            (
                24,
                if self.hotkeys {
                    "Hide   Ctrl+Alt+F9".into()
                } else {
                    "Global hotkeys unavailable".into()
                },
                self.hotkeys,
            ),
            (25, "Minimize".into(), mode != Mode::Overlay),
            (26, "Close TokTock".into(), true),
        ];
        for (id, label, on) in entries.drain(..) {
            let label = wide(&label);
            unsafe {
                AppendMenuW(
                    menu,
                    MF_STRING | if on { 0 } else { MF_GRAYED },
                    id,
                    label.as_ptr(),
                );
            }
        }
        let mut r = RECT::default();
        let id = unsafe {
            GetWindowRect(self.hwnd, &mut r);
            let id = TrackPopupMenu(
                menu,
                TPM_RETURNCMD | TPM_NONOTIFY | TPM_RIGHTALIGN,
                r.right,
                r.top + HIT.with(|h| h.get().title),
                0,
                self.hwnd,
                null(),
            );
            DestroyMenu(menu);
            id
        };
        match id {
            1 => self.switch(Mode::Standard),
            2 => self.switch(Mode::Compact),
            3 => self.switch(Mode::Overlay),
            4 if mode != Mode::Overlay => self.edit().top = !p.top,
            5 => self.edit().locked = !p.locked,
            6 => self.toggle_overlay_input(),
            7 if mode == Mode::Overlay && self.hotkeys => self.edit().no_activate = !p.no_activate,
            8 => self.edit().font = (p.font + 1).min(24),
            9 => self.edit().font = (p.font - 1).max(8),
            10 => {
                if let Some((_, panel)) = &self.opacity {
                    panel.focus();
                } else {
                    match opacity::Panel::open(self.hwnd, p) {
                        Ok(panel) => {
                            self.opacity_attempt = Some(([p.whole, p.background, p.ink], p.effect));
                            self.opacity_saved = self.opacity_attempt;
                            panel.status(&backdrop_status_text(&self.backdrop));
                            self.opacity = Some((mode, panel));
                        }
                        Err(error) => {
                            let message = wide(&format!("Cannot open opacity controls.\n{error}"));
                            let title = wide("TokTock Opacity");
                            unsafe {
                                MessageBoxW(
                                    self.hwnd,
                                    message.as_ptr(),
                                    title.as_ptr(),
                                    MB_OK | MB_ICONERROR,
                                );
                            }
                        }
                    }
                }
                return Ok(true);
            }
            20..=23 => self.edit().compact_fields ^= 1 << (id - 20),
            24 if self.hotkeys => self.visibility(),
            25 if mode != Mode::Overlay => unsafe {
                ShowWindow(self.hwnd, SW_MINIMIZE);
            },
            26 => return Ok(false),
            _ => return Ok(true),
        }
        if matches!(id, 8 | 9)
            && !p.locked
            && mode == Mode::Standard
            && self.rt.app.page == Page::Summary
        {
            self.fit_overview = true;
        }
        if matches!(id, 8 | 9)
            && !p.locked
            && (mode != Mode::Standard || self.rt.app.page != Page::Summary)
        {
            let enlarged = self.profile();
            let dpi = dpi(self.hwnd);
            let mut rect = RECT::default();
            if unsafe { GetWindowRect(self.hwnd, &mut rect) } != 0 {
                let min_width = dp(enlarged.font * 44, dpi);
                let min_height = dp(
                    enlarged.font * if mode == Mode::Standard { 30 } else { 18 },
                    dpi,
                );
                rect.right = rect.right.max(rect.left + min_width);
                rect.bottom = rect.bottom.max(rect.top + min_height);
                position(self.hwnd, rect);
            }
        }
        self.apply_style();
        self.save_rect();
        self.prefs.save(&self.rt.home)?;
        Ok(true)
    }

    fn input(&mut self, message: Message) -> Result<bool> {
        match message {
            Message::Close => return Ok(false),
            Message::Redraw => self.dirty = true,
            Message::Display => restore(self.hwnd, self.profile()),
            Message::Settings if self.profile().effect == BackgroundEffect::Glass => {
                self.apply_backdrop();
                if let Some((_, panel)) = &self.opacity {
                    panel.status(&backdrop_status_text(&self.backdrop));
                }
            }
            Message::Settings => {}
            Message::Dpi(rect) => {
                position(self.hwnd, rect);
                self.dirty = true;
            }
            Message::Focus(focused) => {
                self.runtime_input(if focused {
                    Event::FocusGained
                } else {
                    Event::FocusLost
                });
            }
            Message::Hotkey(GLOBAL_SHOW) if self.hotkeys => self.visibility(),
            Message::Hotkey(GLOBAL_EDIT) if self.hotkeys => {
                self.toggle_overlay_input();
                self.prefs.save(&self.rt.home)?;
            }
            Message::Key(VK_F6, false, _) => return self.menu(),
            Message::Key(code @ (VK_F7 | VK_F8 | VK_F9), false, mods) if mods.is_empty() => {
                self.switch(match code {
                    VK_F7 => Mode::Standard,
                    VK_F8 => Mode::Compact,
                    _ => Mode::Overlay,
                });
                self.prefs.save(&self.rt.home)?;
            }
            Message::Key(code, character, mods) => {
                if let Some(event) = key(code, character, mods, &mut self.utf16)
                    && (self.mode() == Mode::Standard
                        || matches!(
                            event,
                            Event::Key(KeyEvent {
                                code: KeyCode::Char('q'),
                                ..
                            })
                        ))
                {
                    return Ok(self.runtime_input(event));
                }
            }
            Message::Mouse(kind, p) => {
                let Some(surface) = &self.surface else {
                    return Ok(true);
                };
                let (cw, ch) = surface.cell;
                if p.x < 0 || p.y < 0 || p.x >= surface.size.0 || p.y >= surface.size.1 {
                    return Ok(true);
                }
                if p.y < ch * 2 {
                    if kind == WM_LBUTTONDOWN {
                        let right = surface.size.0 - p.x;
                        if right <= CLOSE_CELLS * surface.title_cw {
                            return Ok(false);
                        }
                        if right <= (MENU_CELLS + CLOSE_CELLS) * surface.title_cw {
                            return self.menu();
                        }
                    }
                } else if self.mode() == Mode::Standard {
                    if p.x < 0 || p.y < 0 {
                        return Ok(true);
                    }
                    let kind = match kind {
                        WM_MOUSEMOVE => MouseEventKind::Moved,
                        WM_LBUTTONDOWN => MouseEventKind::Down(MouseButton::Left),
                        _ => return Ok(true),
                    };
                    return Ok(self.runtime_input(Event::Mouse(MouseEvent {
                        kind,
                        column: (p.x / cw) as u16,
                        row: ((p.y - ch * 2) / ch) as u16,
                        modifiers: modifiers(),
                    })));
                }
            }
            Message::Wheel(delta, p) if self.mode() == Mode::Standard => {
                let Some(surface) = &self.surface else {
                    return Ok(true);
                };
                let (cw, ch) = surface.cell;
                if p.x < 0 || p.y < ch * 2 || p.x >= surface.size.0 || p.y >= surface.size.1 {
                    return Ok(true);
                }
                let column = (p.x / cw) as u16;
                let row = ((p.y - ch * 2) / ch) as u16;
                self.wheel += i32::from(delta);
                while self.wheel.abs() >= 120 {
                    let up = self.wheel > 0;
                    self.wheel -= if up { 120 } else { -120 };
                    self.runtime_input(Event::Mouse(MouseEvent {
                        kind: if up {
                            MouseEventKind::ScrollUp
                        } else {
                            MouseEventKind::ScrollDown
                        },
                        column,
                        row,
                        modifiers: modifiers(),
                    }));
                }
            }
            _ => {}
        }
        Ok(true)
    }

    fn draw(&mut self, now: Instant) -> Result<()> {
        let hwnd = self.hwnd;
        if self.hidden || unsafe { IsIconic(hwnd) } != 0 {
            return Ok(());
        }
        let mut rect = RECT::default();
        unsafe {
            GetClientRect(hwnd, &mut rect);
        }
        let size = (rect.right, rect.bottom);
        if size.0 < 1 || size.1 < 1 {
            return Ok(());
        }
        let profile = self.profile();
        let dpi = dpi(hwnd);
        if self
            .surface
            .as_ref()
            .is_none_or(|s| s.dpi != dpi || s.size != size || s.points != profile.font)
        {
            self.surface = Some(Surface::new(size, profile.font, dpi)?);
            self.dirty = true;
        }
        let mode = self.mode();
        let page = self.rt.app.page;
        if mode == Mode::Standard && self.last_page != page {
            let mut rect = RECT::default();
            if unsafe { GetWindowRect(hwnd, &mut rect) } != 0 {
                if page == Page::Compact {
                    self.inline_size = Some((
                        dips(rect.right - rect.left, dpi),
                        dips(rect.bottom - rect.top, dpi),
                    ));
                    if !profile.locked {
                        let ch = self.surface.as_ref().unwrap().cell.1;
                        let cw = self.surface.as_ref().unwrap().cell.0;
                        rect.right = rect.right.min(rect.left + (cw * 76).max(dp(300, dpi)));
                        let compact_rows = if size.0 / self.surface.as_ref().unwrap().cell.0 >= 47 {
                            5
                        } else {
                            8
                        };
                        rect.bottom = rect.top + (ch * (compact_rows + 2)).max(dp(130, dpi));
                        position(hwnd, rect);
                        self.last_page = page;
                        self.dirty = true;
                        return Ok(());
                    }
                } else if let Some((width, height)) = self.inline_size.take()
                    && !profile.locked
                {
                    rect.right = rect.left + dp(width, dpi);
                    rect.bottom = rect.top + dp(height, dpi);
                    position(hwnd, rect);
                    self.last_page = page;
                    self.fit_overview = page == Page::Summary;
                    self.dirty = true;
                    return Ok(());
                }
            }
        }
        let surface = self.surface.as_mut().unwrap();
        let (cw, ch) = surface.cell;
        let cols = (size.0 / cw).clamp(1, 160) as u16;
        let rows = ((size.1 - ch * 2) / ch).clamp(1, 96) as u16;
        if mode == Mode::Standard && self.last_page == Page::Compact && page == Page::Summary {
            self.fit_overview = true;
        }
        self.last_page = page;
        if mode == Mode::Standard
            && self.fit_overview
            && page == Page::Summary
            && (self.rt.app.data.is_some() || self.rt.app.failure.is_some())
        {
            self.fit_overview = false;
            if !profile.locked {
                let needed = render::overview_rows(&self.rt.app, cols).min(96) as i32;
                let mut rect = RECT::default();
                if needed > i32::from(rows) && unsafe { GetWindowRect(hwnd, &mut rect) } != 0 {
                    rect.bottom = rect.top + ch * (needed + 2);
                    position(hwnd, rect);
                    self.dirty = true;
                    return Ok(());
                }
            }
        }
        HIT.with(|h| {
            h.set(Hit {
                title: ch * 2,
                buttons: surface.title_cw * (MENU_CELLS + CLOSE_CELLS),
                edge: dp(5, dpi),
                ..h.get()
            })
        });
        let motion_due = mode == Mode::Standard && self.motion.deadline().is_some_and(|t| now >= t);
        if !self.dirty && !motion_due {
            return Ok(());
        }
        if self.dirty {
            self.native_generation = self.native_generation.wrapping_add(1);
            let native_scope =
                render::native_scope(self.native_generation, surface.cell, surface.dpi);
            if self.terminal.size()? != ratatui::layout::Size::new(cols, rows) {
                self.terminal.backend_mut().resize(cols, rows);
            }
            self.terminal.draw(|f| {
                if mode == Mode::Standard {
                    let phase = self.motion.intro_phase(&self.rt.app, now);
                    let mark = render::draw_phase(f, &mut self.rt.app, Some(phase));
                    self.motion.sync(f, &self.rt.app, mark, now);
                } else {
                    f.render_widget(
                        Paragraph::new(compact(
                            &self.rt.app,
                            profile.compact_fields,
                            cols < 44 || rows < 10,
                        ))
                        .wrap(Wrap { trim: true }),
                        f.area(),
                    );
                }
            })?;
            self.native_frame = native_scope.finish();
            self.dirty = false;
        }
        if motion_due {
            self.dirty |= self.motion.tick(&mut self.terminal, now)?;
        }
        let caption = window_caption(
            mode,
            &self.rt.app.cfg.general.timezone.to_string(),
            mode == Mode::Overlay && profile.passive && self.hotkeys,
            self.hotkeys,
            profile.effect,
            &self.backdrop,
            (size.0 / surface.title_cw - MENU_CELLS - CLOSE_CELLS).max(0) as usize,
        );
        surface.draw(
            hwnd,
            self.terminal.backend().buffer(),
            &caption,
            profile,
            self.rt.app.cfg.ui.theme == "light",
            surface::NativeDraw {
                base_bg: Palette::with_native_color(&self.rt.app.cfg.ui, true)
                    .base
                    .bg
                    .unwrap_or_default(),
                frame: self.native_frame.as_ref().filter(|frame| {
                    frame.matches(self.native_generation, surface.cell, surface.dpi)
                }),
                generation: self.native_generation,
            },
        )
    }

    fn loop_window(&mut self) -> Result<()> {
        loop {
            let mut msg = MSG::default();
            while unsafe { PeekMessageW(&mut msg, null_mut(), 0, 0, PM_REMOVE) } != 0 {
                if msg.message == WM_QUIT {
                    return Ok(());
                }
                if self
                    .opacity
                    .as_ref()
                    .is_some_and(|(_, panel)| panel.route(&msg))
                {
                    self.opacity_events();
                    if self.dirty && self.opacity.is_some() {
                        self.draw(Instant::now())?;
                    }
                    continue;
                }
                unsafe {
                    TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
                self.opacity_events();
                if self.dirty && self.opacity.is_some() {
                    self.draw(Instant::now())?;
                }
            }
            self.opacity_events();
            // PeekMessage can dispatch sent messages without returning a posted
            // message, for example during an external resize.
            while let Some(input) = INBOX.with_borrow_mut(|q| q.pop_front()) {
                if !self.input(input)? {
                    return Ok(());
                }
            }
            let now = Instant::now();
            if backdrop_retry_due(self.backdrop_retry_at, now) {
                self.retry_backdrop_clear();
            }
            match self.rt.tick(now) {
                Tick::Draw => self.dirty = true,
                Tick::Quit => return Ok(()),
                Tick::Idle => {}
            }
            let second = Timestamp::now().as_second();
            if self.mode() != Mode::Standard && second != self.last_second {
                self.last_second = second;
                self.dirty |=
                    self.rt.app.cfg.quota.enabled && self.profile().compact_fields & 1 != 0;
            }
            self.draw(now)?;
            let mut wait = self.rt.wait();
            if let Some(retry_at) = self.backdrop_retry_at {
                wait = wait.min(retry_at.saturating_duration_since(Instant::now()));
            }
            if !self.hidden
                && self.mode() == Mode::Standard
                && unsafe { IsIconic(self.hwnd) } == 0
                && let Some(due) = self.motion.deadline()
            {
                wait = wait.min(due.saturating_duration_since(Instant::now()));
            }
            let ms = wait.as_millis().max(1) as u32;
            let result = unsafe {
                MsgWaitForMultipleObjectsEx(0, null(), ms, QS_ALLINPUT, MWMO_INPUTAVAILABLE)
            };
            ensure!(result != WAIT_FAILED, "Cannot wait for desktop events.");
        }
    }
}

struct Icons {
    large: HICON,
    small: HICON,
}

impl Icons {
    fn load() -> Self {
        // ICO entries contain PNG images. This also works for GNU builds without resources.
        let ico = include_bytes!("../../packaging/windows/toktock.ico");
        let load = |entry: usize, size: i32| unsafe {
            let entry = &ico[6 + entry * 16..][..16];
            let length = u32::from_le_bytes(entry[8..12].try_into().unwrap());
            let offset = u32::from_le_bytes(entry[12..16].try_into().unwrap()) as usize;
            let words: Vec<u32> = ico[offset..offset + length as usize]
                .chunks(4)
                .map(|chunk| {
                    let mut bytes = [0; 4];
                    bytes[..chunk.len()].copy_from_slice(chunk);
                    u32::from_le_bytes(bytes)
                })
                .collect();
            CreateIconFromResourceEx(words.as_ptr().cast(), length, 1, 0x00030000, size, size, 0)
        };
        Self {
            large: load(0, 32),
            small: load(1, 16),
        }
    }
}

impl Drop for Icons {
    fn drop(&mut self) {
        unsafe {
            if !self.large.is_null() {
                DestroyIcon(self.large);
            }
            if !self.small.is_null() {
                DestroyIcon(self.small);
            }
        }
    }
}

struct Window(HWND, #[allow(dead_code)] Icons);
impl Drop for Window {
    fn drop(&mut self) {
        unsafe {
            UnregisterHotKey(self.0, GLOBAL_SHOW as i32);
            UnregisterHotKey(self.0, GLOBAL_EDIT as i32);
            DestroyWindow(self.0);
            UnregisterClassW(wide("TokTock.Desktop").as_ptr(), GetModuleHandleW(null()));
        }
    }
}

fn open_window(p: Profile) -> Result<Window> {
    let class = wide("TokTock.Desktop");
    let title = wide(TITLE);
    let icons = Icons::load();
    unsafe {
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let instance = GetModuleHandleW(null());
        let wc = WNDCLASSW {
            hInstance: instance,
            lpfnWndProc: Some(window_proc),
            lpszClassName: class.as_ptr(),
            hCursor: LoadCursorW(null_mut(), IDC_ARROW),
            hIcon: icons.large,
            ..WNDCLASSW::default()
        };
        ensure!(
            RegisterClassW(&wc) != 0,
            "Cannot register the desktop window."
        );
        let hwnd = CreateWindowExW(
            EX_STYLE,
            class.as_ptr(),
            title.as_ptr(),
            STYLE,
            if p.positioned { p.x } else { 40 },
            if p.positioned { p.y } else { 40 },
            p.width,
            p.height,
            null_mut(),
            null_mut(),
            instance,
            null_mut(),
        );
        ensure!(
            !hwnd.is_null(),
            "Cannot open the desktop window: {}",
            std::io::Error::last_os_error()
        );
        SendMessageW(hwnd, WM_SETICON, ICON_SMALL as usize, icons.small as LPARAM);
        SendMessageW(hwnd, WM_SETICON, ICON_BIG as usize, icons.large as LPARAM);
        Ok(Window(hwnd, icons))
    }
}

pub fn run(home: Home) -> Result<()> {
    let result = launch(home);
    if let Err(error) = &result {
        let message = wide(&error.to_string());
        let title = wide(TITLE);
        unsafe {
            MessageBoxW(
                null_mut(),
                message.as_ptr(),
                title.as_ptr(),
                MB_OK | MB_ICONERROR,
            );
        }
    }
    result
}

fn launch(home: Home) -> Result<()> {
    let _exclusive = home.lock("config/desktop.lock").context(
        "A desktop window is already open for this TokTock folder, or the folder is not writable.",
    )?;
    let prefs = Preferences::load(&home)?;
    let cfg = home.init()?;
    let window = open_window(prefs.profile())?;
    let hwnd = window.0;
    let mods = MOD_CONTROL | MOD_ALT | MOD_NOREPEAT;
    let hotkeys = unsafe {
        let show = RegisterHotKey(hwnd, GLOBAL_SHOW as i32, mods, u32::from(VK_F9)) != 0;
        let edit = RegisterHotKey(hwnd, GLOBAL_EDIT as i32, mods, u32::from(VK_F10)) != 0;
        if show && edit {
            true
        } else {
            if show {
                UnregisterHotKey(hwnd, GLOBAL_SHOW as i32);
            }
            if edit {
                UnregisterHotKey(hwnd, GLOBAL_EDIT as i32);
            }
            false
        }
    };
    // Console CLI and MCP remain unchanged. Only this command drops its console.
    unsafe {
        FreeConsole();
    }
    let mut rt = Runtime::new(home, cfg, false)?;
    rt.app.desktop_colors = true;
    if rt.app.page == Page::Compact {
        rt.app.page = Page::Summary;
    }
    let mut app = Desktop {
        hwnd,
        opacity: None,
        opacity_attempt: None,
        opacity_saved: None,
        backdrop: surface::BackdropStatus {
            effective: None,
            message: "Clear pending".into(),
        },
        backdrop_may_have_glass: false,
        backdrop_retry_at: None,
        backdrop_retry_reason: None,
        rt,
        prefs,
        terminal: Terminal::new(TestBackend::new(1, 1))?,
        motion: render::Motion::default(),
        surface: None,
        hotkeys,
        dirty: true,
        utf16: None,
        last_second: 0,
        hidden: false,
        wheel: 0,
        fit_overview: true,
        last_page: Page::Summary,
        inline_size: None,
        native_generation: 0,
        native_frame: None,
    };
    if !hotkeys {
        app.prefs.profiles[2].passive = false;
        app.prefs.profiles[2].no_activate = false;
    }
    restore(hwnd, app.profile());
    app.apply_style();
    app.apply_backdrop();
    app.draw(Instant::now())?;
    let passive = HIT.with(|h| h.get().no_activate);
    unsafe {
        ShowWindow(
            hwnd,
            if app.mode() == Mode::Overlay || passive {
                SW_SHOWNOACTIVATE
            } else {
                SW_SHOW
            },
        );
    }
    app.rt.app.focused = unsafe { GetFocus() == hwnd };
    let result = app.loop_window();
    if result.is_ok() {
        app.save_rect();
        app.prefs.save(&app.rt.home)?;
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compact_shows_both_limits_before_details_when_space_is_tight() {
        let mut cfg = crate::config::Config::default();
        cfg.quota.enabled = true;
        let mut app = super::super::App::new(cfg, false);
        let now = Timestamp::now().as_second();
        app.quota.captured_at = Some(now);
        app.quota.weekly = Some(crate::quota::Window {
            used_percent: Some(68),
            window_duration_mins: Some(10_080),
            resets_at: Some(now + 3600),
        });
        app.quota.short_term = Some(crate::quota::Window {
            used_percent: Some(80),
            window_duration_mins: Some(300),
            resets_at: Some(now + 1200),
        });
        let lines = compact(&app, 15, true);
        assert_eq!(lines[0].to_string(), "7d   68% used    32% left");
        assert_eq!(lines[1].to_string(), "5h   80% used    20% left");
        assert!(lines[2].to_string().starts_with("7d Reset in"));
        assert_eq!(compact(&app, 0, true).len(), 2);
    }

    #[test]
    fn monitor_restore_handles_unplugged_and_negative_monitors() {
        let window = RECT {
            left: -1800,
            top: -10,
            right: -1000,
            bottom: 690,
        };
        let monitor = RECT {
            left: -1920,
            top: 0,
            right: 0,
            bottom: 1080,
        };
        assert_eq!(clamp(window, monitor).left, -1800);
        let monitor = RECT {
            left: 0,
            top: 0,
            right: 1920,
            bottom: 1080,
        };
        let moved = clamp(window, monitor);
        assert_eq!(
            (moved.left, moved.top, moved.right - moved.left),
            (0, 0, 800)
        );
        assert_eq!(dips(dp(1000, 144), 144), 1000);
    }

    #[test]
    fn frameless_hit_tests_keep_resize_and_overlay_separate() {
        let frame = RECT {
            left: 0,
            top: 0,
            right: 480,
            bottom: 300,
        };
        let normal = Hit {
            title: 40,
            buttons: 130,
            edge: 6,
            ..Hit::default()
        };
        assert_eq!(
            hit_test(frame, POINT { x: 1, y: 1 }, normal),
            HTTOPLEFT as i32
        );
        assert_eq!(
            hit_test(frame, POINT { x: 80, y: 15 }, normal),
            HTCAPTION as i32
        );
        assert_eq!(
            hit_test(frame, POINT { x: 450, y: 15 }, normal),
            HTCLIENT as i32
        );
        assert_eq!(
            hit_test(
                frame,
                POINT { x: 80, y: 15 },
                Hit {
                    locked: true,
                    ..normal
                }
            ),
            HTCLIENT as i32
        );
        assert_eq!(
            hit_test(
                frame,
                POINT { x: 80, y: 15 },
                Hit {
                    passive: true,
                    ..normal
                }
            ),
            HTTRANSPARENT
        );
    }

    #[test]
    fn narrow_click_through_failure_caption_keeps_recovery_and_reason() {
        let status = retry_backdrop_status(
            "Glass not applied: Windows Transparency effects are disabled; Clear reset failed",
            surface::BackdropStatus {
                effective: None,
                message: "Clear reset failed (HRESULT 0x80070057)".into(),
            },
        );
        for dpi in [96, 120, 144, 192] {
            for font in [8, 12, 24] {
                let surface = Surface::new((dp(300, dpi), dp(130, dpi)), font, dpi).unwrap();
                let cells = (surface.size.0 / surface.title_cw - MENU_CELLS - CLOSE_CELLS) as usize;
                let caption = window_caption(
                    Mode::Overlay,
                    "UTC",
                    true,
                    true,
                    BackgroundEffect::Glass,
                    &status,
                    cells,
                );
                assert!(
                    caption.lines().all(|line| line.chars().count() <= cells),
                    "{caption:?} exceeds {cells} cells at {dpi} DPI"
                );
                assert_eq!(caption, "Ctrl+Alt+F10 CLOSE\nEffects off");
                for (mut applied, enabled, expected) in [
                    (false, true, "Clear: DWM refused"),
                    (true, false, "Clear: Effects off"),
                ] {
                    let fallback = surface::backdrop_result_for_hwnd(
                        BackgroundEffect::Glass,
                        Some(22621),
                        Some(enabled),
                        &mut applied,
                        |_| if enabled { -1 } else { 0 },
                    );
                    assert!(!applied);
                    let caption = window_caption(
                        Mode::Overlay,
                        "UTC",
                        true,
                        true,
                        BackgroundEffect::Glass,
                        &fallback,
                        cells,
                    );
                    assert!(caption.lines().all(|line| line.chars().count() <= cells));
                    assert!(caption.contains("Ctrl+Alt+F10"));
                    assert_eq!(caption.lines().nth(1), Some(expected));
                }
            }
        }
    }

    #[test]
    fn title_uses_current_mode_and_zone_without_brand_or_residual_logo() {
        let clear = surface::BackdropStatus {
            effective: Some(BackgroundEffect::Clear),
            message: "Clear active".into(),
        };
        for mode in [Mode::Standard, Mode::Compact, Mode::Overlay] {
            let caption = window_caption(
                mode,
                "Asia/Tokyo",
                false,
                true,
                BackgroundEffect::Clear,
                &clear,
                48,
            );
            assert_eq!(caption, format!("{}  |  Asia/Tokyo", mode.name()));
            let short = window_caption(
                mode,
                "America/Argentina/Buenos_Aires",
                true,
                true,
                BackgroundEffect::Clear,
                &clear,
                20,
            );
            assert!(short.starts_with(mode.name()));
            assert!(short.contains("…\nCtrl+Alt+F10"));
        }
    }

    #[test]
    fn setting_change_notification_is_queued_for_backdrop_recheck() {
        for message in [WM_SETTINGCHANGE, WM_THEMECHANGED] {
            INBOX.with_borrow_mut(|queue| queue.clear());
            unsafe {
                window_proc(null_mut(), message, 0, 0);
            }
            let queued = INBOX.with_borrow(|queue| {
                queue.len() == 1 && matches!(queue.front(), Some(Message::Settings))
            });
            assert!(queued, "settings notification {message} was not queued");
        }
        INBOX.with_borrow_mut(|queue| queue.clear());
    }

    #[test]
    fn backdrop_caption_does_not_claim_clear_after_reset_failure() {
        assert_eq!(
            backdrop_caption(
                BackgroundEffect::Clear,
                None,
                "Clear reset failed (HRESULT 0x80070057)"
            ),
            "  |  Clear reset failed (HRESULT 0x80070057)"
        );
        assert_eq!(
            backdrop_caption(
                BackgroundEffect::Glass,
                None,
                "Windows rejected Glass; Clear reset failed (HRESULT 0x80070057)"
            ),
            "  |  Windows rejected Glass; Clear reset failed (HRESULT 0x80070057)"
        );
    }

    #[test]
    fn backdrop_caption_reports_clear_recovery_and_preserves_original_reason() {
        let original_reason = "Windows rejected Glass; Clear reset failed (HRESULT 0x80070057)";
        let failed = retry_backdrop_status(
            original_reason,
            surface::BackdropStatus {
                effective: None,
                message: "Clear reset failed (HRESULT 0x80070057)".into(),
            },
        );
        assert_eq!(failed.effective, None);
        assert!(failed.message.contains("Windows rejected Glass"));
        assert!(failed.message.contains("automatic Clear retry failed"));
        let visible_status = backdrop_status_text(&failed);
        assert!(visible_status.starts_with("Close window to clear backdrop."));
        assert!(visible_status.contains("Windows rejected Glass"));
        let caption = window_caption(
            Mode::Standard,
            "UTC",
            false,
            true,
            BackgroundEffect::Clear,
            &failed,
            256,
        );
        assert!(caption.starts_with("CLOSE\n"));
        assert!(caption.contains("Windows rejected Glass"));
        assert!(
            backdrop_caption(BackgroundEffect::Clear, failed.effective, &failed.message)
                .contains("Windows rejected Glass")
        );

        let recovered = retry_backdrop_status(
            original_reason,
            surface::BackdropStatus {
                effective: Some(BackgroundEffect::Clear),
                message: "Clear active".into(),
            },
        );

        assert!(recovered.message.contains("Windows rejected Glass"));
        assert!(recovered.message.contains("Clear active"));
        assert!(
            backdrop_caption(
                BackgroundEffect::Clear,
                recovered.effective,
                &recovered.message
            )
            .contains("Windows rejected Glass")
        );
    }

    #[test]
    fn failed_backdrop_reset_schedules_one_second_retries() {
        let now = Instant::now();
        let failed = surface::BackdropStatus {
            effective: None,
            message: "Clear reset failed (HRESULT 0x80070057)".into(),
        };
        let retry_at = next_backdrop_retry(&failed, now, true);

        assert_eq!(retry_at, Some(now + Duration::from_secs(1)));
        assert!(!backdrop_retry_due(retry_at, now));
        assert!(backdrop_retry_due(retry_at, now + Duration::from_secs(1)));
        assert_eq!(
            next_backdrop_retry(&failed, now + Duration::from_secs(1), false),
            None,
            "a failed automatic retry must leave recovery to the user"
        );

        let cleared = surface::BackdropStatus {
            effective: Some(BackgroundEffect::Clear),
            message: "Clear active".into(),
        };
        assert_eq!(next_backdrop_retry(&cleared, now, true), None);
        assert!(!backdrop_retry_due(None, now + Duration::from_secs(1)));
    }
}
