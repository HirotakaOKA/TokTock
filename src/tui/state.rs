use super::settings::{self, Settings};
use crate::{
    aggregate::Period,
    config::{Config, Ui},
    dashboard::{Dashboard, Range, Selection},
    domain::Provider,
};
use crossterm::event::{KeyCode, KeyEvent, KeyEventKind, KeyModifiers, MouseEvent, MouseEventKind};
use ratatui::layout::{Position, Rect};
use std::time::{Duration, Instant};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Page {
    Compact,
    Summary,
    Trend,
    Models,
    Settings,
    Diagnostics,
    Demand,
    Activity,
    Help,
}

impl Page {
    fn from_config(ui: &Ui) -> Self {
        match ui.start_view.as_str() {
            "summary" => Self::Summary,
            "trend" => Self::Trend,
            "models" => Self::Models,
            "diagnostics" => Self::Diagnostics,
            _ => Self::Compact,
        }
    }
}

pub enum Effect {
    None,
    Draw,
    Query,
    Scan(bool),
    RefreshLimits,
    Save(Box<Config>),
    Quit,
}

pub struct App {
    pub cfg: Config,
    pub(super) desktop_colors: bool,
    pub page: Page,
    pub selection: Selection,
    pub data: Option<Dashboard>,
    pub pinned: bool,
    pub scroll: usize,
    pub selected: usize,
    pub trend_account: bool,
    pub settings: Option<Settings>,
    pub dates: Option<String>,
    pub failure: Option<String>,
    pub notice: Option<String>,
    pub saving: bool,
    pub scanning: bool,
    pub(super) idle_emoji: String,
    pub pending_query: bool,
    pub watching: bool,
    pub update: Option<String>,
    pub quota: crate::quota::View,
    pub quota_target: Rect,
    pub countdown_visible: bool,
    pub area: Rect,
    pub(super) focused: bool,
    last_action: Instant,
    previous: Page,
    config_only: bool,
}

impl App {
    pub fn new(cfg: Config, config_only: bool) -> Self {
        let page = if config_only {
            Page::Settings
        } else {
            Page::from_config(&cfg.ui)
        };
        Self {
            page,
            desktop_colors: false,
            previous: Page::Compact,
            selection: Selection::new(&cfg),
            data: None,
            pinned: false,
            scroll: 0,
            selected: usize::MAX,
            trend_account: false,
            settings: config_only.then(|| Settings::new(&cfg)),
            dates: None,
            failure: None,
            notice: None,
            saving: false,
            scanning: false,
            idle_emoji: Self::choose_idle_emoji(&cfg.ui),
            pending_query: false,
            watching: false,
            update: None,
            quota: crate::quota::View::default(),
            quota_target: Rect::default(),
            countdown_visible: false,
            area: Rect::default(),
            focused: true,
            last_action: Instant::now(),
            config_only,
            cfg,
        }
    }

    fn choose_idle_emoji(ui: &Ui) -> String {
        let defaults = Ui::IDLE_EMOJI;
        let choice = fastrand::usize(..defaults.len() + ui.extra_idle_emoji.len());
        if choice < defaults.len() {
            defaults[choice].into()
        } else {
            ui.extra_idle_emoji[choice - defaults.len()].clone()
        }
    }

    pub(super) fn set_scanning(&mut self, scanning: bool) {
        if self.scanning && !scanning {
            self.idle_emoji = Self::choose_idle_emoji(&self.cfg.ui);
        }
        self.scanning = scanning;
    }

    pub(super) fn scan_status_emoji(&self, ascii: bool) -> &str {
        match (ascii, self.scanning) {
            (true, false) => ":)",
            (true, true) => ":o",
            (false, true) => &self.cfg.ui.scan_emoji,
            (false, false) => &self.idle_emoji,
        }
    }

    fn visit(&mut self, page: Page) -> Effect {
        if page == Page::Settings {
            self.previous = self.page;
            self.settings = Some(Settings::new(&self.cfg));
        } else {
            self.settings = None
        }
        if page == Page::Compact {
            self.pinned = false;
        }
        self.dates = None;
        self.page = page;
        self.trend_account = false;
        let activity = page == Page::Activity || page == Page::Settings && self.selection.activity;
        let changed = self.selection.activity != activity;
        self.selection.activity = activity;
        self.scroll = 0;
        self.selected = usize::MAX;
        self.notice = None;
        if changed { Effect::Query } else { Effect::Draw }
    }
    pub fn saved(&mut self, cfg: Config) -> Effect {
        if cfg.ui.extra_idle_emoji != self.cfg.ui.extra_idle_emoji {
            self.idle_emoji = Self::choose_idle_emoji(&cfg.ui);
        }
        self.cfg = cfg;
        self.selection = Selection::new(&self.cfg);
        self.saving = false;
        self.last_action = Instant::now();
        if self.config_only {
            return Effect::Quit;
        }
        self.visit(self.previous);
        self.notice = Some("Saved".into());
        self.data = None;
        Effect::Query
    }
    fn query(&mut self) -> Effect {
        self.scroll = 0;
        self.selected = usize::MAX;
        self.notice = None;
        Effect::Query
    }
    pub fn expire(&mut self, now: Instant) -> bool {
        if self.cfg.ui.auto_compact
            && self.focused
            && self.page != Page::Compact
            && self.page != Page::Settings
            && self.dates.is_none()
            && !self.pinned
            && now.duration_since(self.last_action)
                >= Duration::from_secs(self.cfg.ui.compact_after_seconds)
        {
            self.visit(Page::Compact);
            return true;
        }
        false
    }
    pub fn touch(&mut self) {
        self.last_action = Instant::now();
    }
    pub fn focus(&mut self, gained: bool) -> Effect {
        self.focused = gained;
        if gained {
            self.touch();
            Effect::Draw
        } else {
            Effect::None
        }
    }
    fn date_key(&mut self, code: KeyCode) -> Effect {
        let input = self.dates.as_mut().unwrap();
        self.notice = None;
        match code {
            KeyCode::Esc => self.dates = None,
            KeyCode::Backspace => {
                input.pop();
            }
            KeyCode::Char(c)
                if (c.is_ascii_digit() || c == '-' || c == '.') && input.len() < 22 =>
            {
                input.push(c)
            }
            KeyCode::Enter => match Range::parse(input, &self.cfg.general.timezone) {
                Ok(range) => {
                    self.selection.range = range;
                    self.dates = None;
                    return self.query();
                }
                Err(e) => self.notice = Some(e.to_string()),
            },
            _ => return Effect::None,
        }
        Effect::Draw
    }
    fn move_vertical(&mut self, delta: isize) -> Effect {
        if self.page == Page::Trend {
            let max = if self.trend_account {
                self.quota
                    .account
                    .usage
                    .as_ref()
                    .map_or(0, |u| u.days().len().saturating_sub(1))
            } else {
                self.data
                    .as_ref()
                    .map_or(0, |d| d.series.len().saturating_sub(1))
            };
            self.selected = self.selected.min(max).saturating_add_signed(delta).min(max);
        } else {
            self.scroll = self.scroll.saturating_add_signed(delta);
        }
        Effect::Draw
    }
    pub fn mouse(&mut self, ev: MouseEvent) -> Effect {
        if !self.area.contains(Position::new(ev.column, ev.row)) {
            return Effect::None;
        }
        self.touch();
        match ev.kind {
            MouseEventKind::Down(crossterm::event::MouseButton::Left)
                if self.quota_target.contains(Position::new(ev.column, ev.row)) =>
            {
                Effect::RefreshLimits
            }
            MouseEventKind::Moved | MouseEventKind::Down(_)
                if self.page == Page::Compact
                    && (self.cfg.ui.hover_expand || matches!(ev.kind, MouseEventKind::Down(_))) =>
            {
                self.visit(Page::Summary)
            }
            MouseEventKind::ScrollUp if self.page != Page::Settings => self.move_vertical(-1),
            MouseEventKind::ScrollDown if self.page != Page::Settings => self.move_vertical(1),
            _ => Effect::None,
        }
    }
    pub fn key(&mut self, ev: KeyEvent) -> Effect {
        if ev.kind == KeyEventKind::Release {
            return Effect::None;
        }
        self.touch();
        if ev.modifiers.contains(KeyModifiers::CONTROL) && ev.code == KeyCode::Char('c') {
            return Effect::Quit;
        }
        if self.saving {
            return Effect::None;
        }
        if let Some(editor) = &mut self.settings {
            let action = editor.key(ev);
            self.notice = None;
            return match action {
                settings::Action::None => Effect::Draw,
                settings::Action::Quit => Effect::Quit,
                settings::Action::Cancel => {
                    if self.config_only {
                        Effect::Quit
                    } else {
                        self.visit(self.previous)
                    }
                }
                settings::Action::Save(config) => {
                    self.saving = true;
                    Effect::Save(config)
                }
            };
        }
        if self.dates.is_some() {
            return self.date_key(ev.code);
        }
        use KeyCode::*;
        match ev.code {
            Char('q') => Effect::Quit,
            Esc => self.visit(Page::Compact),
            Enter | Char(' ') => {
                if self.page == Page::Compact {
                    self.visit(Page::Summary);
                    self.pinned = ev.code == Char(' ');
                } else {
                    self.pinned = !self.pinned
                }
                Effect::Draw
            }
            Char('1') => self.visit(Page::Summary),
            Char('2') => self.visit(Page::Trend),
            Char('3') => self.visit(Page::Models),
            Char('6') => self.visit(Page::Activity),
            Char('5') => self.visit(Page::Demand),
            Char('4') => self.visit(Page::Settings),
            Char('d' | 'D') => self.visit(Page::Diagnostics),
            Char('?') | F(1) => self.visit(Page::Help),
            Char('l' | 'L') => Effect::RefreshLimits,
            Char('r' | 'R') => {
                self.notice = None;
                Effect::Scan(ev.code == Char('R'))
            }
            Char('o') if self.page == Page::Activity => {
                if let Some(d) = &self.data
                    && d.selection == self.selection
                {
                    let next = self
                        .selection
                        .activity_project
                        .as_ref()
                        .and_then(|key| {
                            d.activity_projects
                                .iter()
                                .position(|candidate| key == candidate)
                        })
                        .map_or(0, |index| index + 1);
                    self.selection.activity_project = d.activity_projects.get(next).cloned();
                    self.query()
                } else {
                    Effect::None
                }
            }
            Char('a') if self.page == Page::Trend => {
                self.trend_account = !self.trend_account;
                self.selected = usize::MAX;
                Effect::Draw
            }
            Char('p') => {
                self.selection.activity_project = None;
                self.selection.next_provider();
                self.query()
            }
            Char('m') => {
                self.selection.activity_project = None;
                if let Some(d) = &self.data {
                    self.selection.next_model(&d.models)
                }
                self.query()
            }
            Char('b') => {
                self.selection.alternate_group();
                self.query()
            }
            Char('g') => {
                if self.page != Page::Trend {
                    self.visit(Page::Trend);
                }
                self.selection.grain = (self.selection.grain + 1) % Ui::GRAINS.len();
                self.query()
            }
            Char('c') => {
                let effect = self.visit(Page::Trend);
                self.dates = Some(String::new());
                effect
            }
            Char('0') => {
                self.selection = Selection::new(&self.cfg);
                self.selection.provider = None;
                self.selection.activity = self.page == Page::Activity;
                self.query()
            }
            Tab | BackTab => {
                let next = matches!(ev.code, Tab);
                self.visit(match (self.page, next) {
                    (Page::Summary, true) | (Page::Models, false) => Page::Trend,
                    (Page::Trend, true) | (Page::Demand, false) => Page::Models,
                    (Page::Models, true) | (Page::Diagnostics, false) => Page::Demand,
                    (Page::Demand, true) | (Page::Summary, false) => Page::Diagnostics,
                    _ => Page::Summary,
                })
            }
            Left | Right | Char('[' | ']')
                if matches!(self.page, Page::Demand | Page::Activity) =>
            {
                Effect::None
            }
            Left | Right | Char('[' | ']') => {
                let delta = if matches!(ev.code, Left | Char('[')) {
                    -1
                } else {
                    1
                };
                if self.page == Page::Models {
                    self.selection.shift_period(delta)
                } else {
                    if !matches!(self.page, Page::Summary | Page::Trend) {
                        self.visit(Page::Trend);
                    }
                    self.selection.range.shift(delta)
                }
                self.query()
            }
            Up | Char('k') => self.move_vertical(-1),
            Down | Char('j') => self.move_vertical(1),
            PageUp => self.move_vertical(-8),
            PageDown => self.move_vertical(8),
            Home => {
                self.selected = 0;
                self.scroll = 0;
                Effect::Draw
            }
            End => {
                self.selected = usize::MAX;
                self.scroll = usize::MAX;
                Effect::Draw
            }
            _ => Effect::None,
        }
    }
    pub fn filter_name(&self) -> String {
        let provider = match self.selection.provider {
            None => "All",
            Some(Provider::Codex) => "Codex",
            Some(Provider::ClaudeCode) => "Claude Code",
        };
        match &self.selection.model {
            Some(m) => format!("{provider} / {m}"),
            None => provider.into(),
        }
    }
    pub fn scope(&self) -> &'static str {
        match self.selection.period {
            Period::Week => "Week",
            Period::Today => "Today",
            Period::Month => "Month",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn key(app: &mut App, c: KeyCode) -> Effect {
        app.key(KeyEvent::new(c, KeyModifiers::NONE))
    }

    #[test]
    fn legacy_config_keeps_overview_open_and_manual_compact_available() {
        let cfg: Config =
            toml::from_str("[ui]\nstart_view = 'summary'\ncompact_after_seconds = 2\n").unwrap();
        assert!(!cfg.ui.auto_compact);
        let mut a = App::new(cfg, false);
        assert_eq!(a.page, Page::Summary);
        assert!(!a.expire(a.last_action + Duration::from_secs(60)));
        assert_eq!(a.page, Page::Summary);
        key(&mut a, KeyCode::Esc);
        assert_eq!(a.page, Page::Compact);
        key(&mut a, KeyCode::Enter);
        assert_eq!(a.page, Page::Summary);
    }

    #[test]
    fn wheel_scrolls_without_enabling_hover_expansion() {
        let mut cfg = Config::default();
        cfg.ui.hover_expand = false;
        let mut a = App::new(cfg, false);
        a.area = Rect::new(0, 0, 60, 7);
        let mut event = MouseEvent {
            kind: MouseEventKind::Moved,
            row: 2,
            column: 10,
            modifiers: KeyModifiers::NONE,
        };
        a.mouse(event);
        assert_eq!(a.page, Page::Compact);
        key(&mut a, KeyCode::Enter);
        event.kind = MouseEventKind::ScrollDown;
        assert!(matches!(a.mouse(event), Effect::Draw));
        assert_eq!(a.scroll, 1);
        event.row = 7;
        assert!(matches!(a.mouse(event), Effect::None));
        assert_eq!(a.scroll, 1);
        event.row = 2;
        event.kind = MouseEventKind::ScrollUp;
        assert!(matches!(a.mouse(event), Effect::Draw));
        assert_eq!(a.scroll, 0);
    }

    #[test]
    fn losing_focus_suspends_idle_collapse_until_the_window_is_active_again() {
        let mut a = App::new(Config::default(), false);
        a.cfg.ui.auto_compact = true;
        key(&mut a, KeyCode::Char('2'));
        a.last_action = Instant::now() - Duration::from_secs(12);
        a.focus(false);
        assert!(!a.expire(Instant::now()));
        a.focus(true);
        assert!(!a.expire(Instant::now()));
        assert_eq!(a.page, Page::Trend);
        assert!(a.expire(Instant::now() + Duration::from_secs(12)));
        assert_eq!(a.page, Page::Compact);
    }
    #[test]
    fn hover_respects_area_pin_settings_and_idle() {
        let mut a = App::new(Config::default(), false);
        a.cfg.ui.auto_compact = true;
        a.area = Rect::new(0, 0, 60, 7);
        let mut m = MouseEvent {
            kind: MouseEventKind::Moved,
            row: 10,
            column: 20,
            modifiers: KeyModifiers::NONE,
        };
        a.mouse(m);
        assert_eq!(a.page, Page::Compact);
        m.row = 1;
        a.mouse(m);
        assert_eq!(a.page, Page::Summary);
        let later = || Instant::now() + Duration::from_secs(12);
        assert!(a.expire(later()));
        key(&mut a, KeyCode::Char(' '));
        assert!(!a.expire(later()));
        key(&mut a, KeyCode::Esc);
        assert!(!a.pinned);
        key(&mut a, KeyCode::Char('4'));
        assert!(!a.expire(later()));
        key(&mut a, KeyCode::Esc);
        key(&mut a, KeyCode::Char('c'));
        assert!(!a.expire(later()));
        key(&mut a, KeyCode::Esc);
        assert!(a.expire(later()));
        a.cfg.ui.hover_expand = false;
        a.mouse(m);
        assert_eq!(a.page, Page::Compact);
        key(&mut a, KeyCode::Enter);
        assert_eq!(a.page, Page::Summary);
    }

    #[test]
    fn arrows_change_the_range_of_the_current_dashboard_tab() {
        let mut a = App::new(Config::default(), false);
        key(&mut a, KeyCode::Char('1'));
        let start = a.selection.range.clone();
        assert!(matches!(key(&mut a, KeyCode::Right), Effect::Query));
        assert_eq!(a.page, Page::Summary);
        let overview_range = a.selection.range.clone();
        assert_ne!(overview_range, start);
        key(&mut a, KeyCode::Char('2'));
        assert!(matches!(key(&mut a, KeyCode::Left), Effect::Query));
        assert_eq!(a.page, Page::Trend);
        assert_eq!(a.selection.range, start);
        key(&mut a, KeyCode::Char('3'));
        let period = a.selection.period;
        assert!(matches!(key(&mut a, KeyCode::Right), Effect::Query));
        assert_eq!(a.page, Page::Models);
        assert_ne!(a.selection.period, period);
        assert_eq!(a.selection.range, start);
        key(&mut a, KeyCode::Tab);
        assert_eq!(a.page, Page::Demand);
        key(&mut a, KeyCode::BackTab);
        assert_eq!(a.page, Page::Models);
    }
}
