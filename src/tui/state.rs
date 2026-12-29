use super::settings::{self, Settings};
use crate::{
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
    pub(super) const TABS: [(Self, char, &'static str); 8] = [
        (Self::Summary, '1', "Overview"),
        (Self::Models, '3', "Breakdown"),
        (Self::Trend, '2', "Trend"),
        (Self::Demand, '5', "Demand"),
        (Self::Activity, '6', "Activity"),
        (Self::Settings, '4', "Settings"),
        (Self::Diagnostics, 'd', "Diagnostics"),
        (Self::Help, '?', "Help"),
    ];

    fn step_tab(self, forward: bool) -> Self {
        let Some(index) = Self::TABS.iter().position(|&(page, _, _)| page == self) else {
            return Self::Summary;
        };
        let len = Self::TABS.len();
        let step = if forward { 1 } else { len - 1 };
        let mut index = (index + step) % len;
        // Settings is a modal editor, where Tab moves between fields.
        if Self::TABS[index].0 == Self::Settings {
            index = (index + step) % len;
        }
        Self::TABS[index].0
    }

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
    pub legend_below: bool,
    pub inspecting: bool,
    pub model_cursor: usize,
    pub pending_query: bool,
    pub watching: bool,
    pub update: Option<String>,
    pub quota: crate::quota::View,
    pub countdown_visible: bool,
    pub area: Rect,
    pub(super) tab_hits: Vec<(Rect, Page)>,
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
            legend_below: false,
            inspecting: false,
            model_cursor: 0,
            pending_query: false,
            watching: false,
            update: None,
            quota: crate::quota::View::default(),
            countdown_visible: false,
            area: Rect::default(),
            tab_hits: Vec::new(),
            focused: true,
            last_action: Instant::now(),
            config_only,
            cfg,
        }
    }

    pub(super) fn set_scanning(&mut self, scanning: bool) {
        self.scanning = scanning;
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
        self.model_cursor = 0;
        self.inspecting = false;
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
        let defaults = Selection::new(&cfg);
        if cfg.ui.range != self.cfg.ui.range {
            self.selection.apply_range(&defaults);
        }
        if cfg.ui.provider != self.cfg.ui.provider {
            self.selection.provider = defaults.provider;
            self.selection.model = None;
            self.selection.activity_project = None;
        }
        if cfg.ui.share_by != self.cfg.ui.share_by {
            self.selection.by = defaults.by;
        }
        if cfg.ui.granularity != self.cfg.ui.granularity {
            self.selection.grain = defaults.grain;
        }
        self.cfg = cfg;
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
        self.model_cursor = 0;
        self.inspecting = false;
        self.scroll = 0;
        self.selected = usize::MAX;
        self.notice = None;
        Effect::Query
    }
    fn range_query(&mut self) -> Effect {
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
                    return self.range_query();
                }
                Err(e) => self.notice = Some(e.to_string()),
            },
            _ => return Effect::None,
        }
        Effect::Draw
    }
    fn move_vertical(&mut self, delta: isize) -> Effect {
        if self.inspecting {
            self.scroll = self.scroll.saturating_add_signed(delta);
            return Effect::Draw;
        }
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
            if self.page == Page::Models {
                let last = self
                    .data
                    .as_ref()
                    .map_or(0, |d| d.ranking.len().saturating_sub(1));
                self.model_cursor = self
                    .model_cursor
                    .min(last)
                    .saturating_add_signed(delta)
                    .min(last);
            }
            self.scroll = self.scroll.saturating_add_signed(delta);
        }
        Effect::Draw
    }
    pub fn mouse(&mut self, ev: MouseEvent) -> Effect {
        if !self.area.contains(Position::new(ev.column, ev.row)) {
            return Effect::None;
        }
        self.touch();
        if matches!(
            ev.kind,
            MouseEventKind::Down(crossterm::event::MouseButton::Left)
        ) && self.settings.is_none()
            && self.dates.is_none()
            && !self.saving
            && let Some(&(_, page)) = self
                .tab_hits
                .iter()
                .find(|(area, _)| area.contains(Position::new(ev.column, ev.row)))
        {
            return if page == self.page {
                Effect::None
            } else {
                self.visit(page)
            };
        }
        match ev.kind {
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
            Char('v' | 'V')
                if self.page == Page::Summary
                    && ev.kind == KeyEventKind::Press
                    && KeyModifiers::SHIFT.contains(ev.modifiers) =>
            {
                self.legend_below = !self.legend_below;
                Effect::Draw
            }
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
            Char('i') if matches!(self.page, Page::Trend | Page::Models) && !self.trend_account => {
                self.inspecting = !self.inspecting;
                self.scroll = if !self.inspecting && self.page == Page::Models {
                    self.model_cursor
                } else {
                    0
                };
                Effect::Draw
            }
            Char('a') if self.page == Page::Trend => {
                self.inspecting = false;
                self.scroll = 0;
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
                if let Some(d) = &self.data
                    && d.selection.provider == self.selection.provider
                {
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
            Tab | BackTab => self.visit(
                self.page
                    .step_tab(ev.code == Tab && !ev.modifiers.contains(KeyModifiers::SHIFT)),
            ),
            Left | Right | Char('[' | ']')
                if matches!(self.page, Page::Demand | Page::Activity) || self.trend_account =>
            {
                Effect::None
            }
            Left | Right | Char('[' | ']') => {
                let delta = if matches!(ev.code, Left | Char('[')) {
                    -1
                } else {
                    1
                };
                if !matches!(self.page, Page::Summary | Page::Trend | Page::Models) {
                    self.visit(Page::Trend);
                }
                self.selection.shift_range(delta);
                self.range_query()
            }
            Up | Down if self.page == Page::Summary => {
                if self.selection.toggle_range() {
                    self.range_query()
                } else {
                    Effect::Draw
                }
            }
            Up | Char('k') => self.move_vertical(-1),
            Down | Char('j') => self.move_vertical(1),
            PageUp => self.move_vertical(-8),
            PageDown => self.move_vertical(8),
            Home if self.inspecting => {
                self.scroll = 0;
                Effect::Draw
            }
            End if self.inspecting => {
                self.scroll = usize::MAX;
                Effect::Draw
            }
            Home => {
                self.selected = 0;
                self.model_cursor = 0;
                self.scroll = 0;
                Effect::Draw
            }
            End => {
                self.selected = usize::MAX;
                self.model_cursor = usize::MAX;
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
    pub fn scope(&self) -> String {
        self.selection.range.label()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn tabs_follow_visible_order_in_both_directions() {
        let mut app = App::new(Config::default(), false);
        key(&mut app, KeyCode::Char('1'));
        for page in [
            Page::Models,
            Page::Trend,
            Page::Demand,
            Page::Activity,
            Page::Diagnostics,
            Page::Help,
            Page::Summary,
        ] {
            key(&mut app, KeyCode::Tab);
            assert_eq!(app.page, page);
        }
        key(&mut app, KeyCode::BackTab);
        assert_eq!(app.page, Page::Help);
        key(&mut app, KeyCode::Char('4'));
        key(&mut app, KeyCode::Tab);
        assert!(app.settings.is_some());
        key(&mut app, KeyCode::Esc);
        assert_eq!(app.page, Page::Help);
    }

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
    fn arrows_preserve_trend_selection_and_breakdown_scrolling() {
        let dir = tempfile::tempdir().unwrap();
        let home = crate::config::Home::at(dir.path().to_owned()).unwrap();
        let cfg = home.init().unwrap();
        let db = crate::db::writer(&home.database(&cfg).unwrap()).unwrap();
        let dashboard = Dashboard::read(
            &db,
            &cfg,
            Selection::new(&cfg),
            "2026-08-20T14:35:00Z".parse().unwrap(),
        )
        .unwrap();
        let mut app = App::new(cfg, false);
        app.data = Some(dashboard);
        let range = app.selection.range.label().to_owned();

        key(&mut app, KeyCode::Char('2'));
        key(&mut app, KeyCode::Home);
        assert!(matches!(key(&mut app, KeyCode::Down), Effect::Draw));
        assert_eq!(app.selected, 1);
        assert!(matches!(key(&mut app, KeyCode::Up), Effect::Draw));
        assert_eq!(app.selected, 0);
        assert_eq!(app.selection.range.label(), range.as_str());

        key(&mut app, KeyCode::Char('3'));
        app.scroll = 2;
        assert!(matches!(key(&mut app, KeyCode::Up), Effect::Draw));
        assert_eq!(app.scroll, 1);
        assert!(matches!(key(&mut app, KeyCode::Down), Effect::Draw));
        assert_eq!(app.scroll, 2);
        assert_eq!(app.selection.range.label(), range.as_str());
    }

    #[test]
    fn range_changes_keep_trend_selection_and_breakdown_scroll_positions() {
        for page in [Page::Summary, Page::Trend, Page::Models] {
            let mut app = App::new(Config::default(), false);
            app.page = page;
            app.selected = 4;
            app.scroll = 9;

            if page == Page::Summary {
                assert!(matches!(key(&mut app, KeyCode::Up), Effect::Query));
                assert_eq!(app.selection.range.label(), "24h");
            }
            assert!(matches!(key(&mut app, KeyCode::Right), Effect::Query));
            assert_eq!(app.selection.range.label(), "Week");
            assert_eq!((app.selected, app.scroll), (4, 9), "{page:?}");
        }

        let mut app = App::new(Config::default(), false);
        let range = app.selection.range.label();
        key(&mut app, KeyCode::Char('4'));
        key(&mut app, KeyCode::Down);
        key(&mut app, KeyCode::Enter);
        app.key(KeyEvent::new(KeyCode::Char('u'), KeyModifiers::CONTROL));
        for value in "05:00".chars() {
            key(&mut app, KeyCode::Char(value));
        }
        key(&mut app, KeyCode::Left);
        key(&mut app, KeyCode::Right);
        assert_eq!(app.selection.range.label(), range);
        assert!(app.settings.as_ref().unwrap().editing());
        key(&mut app, KeyCode::Enter);
        let Effect::Save(cfg) = key(&mut app, KeyCode::Char('s')) else {
            panic!("edited setting was not submitted")
        };
        assert_eq!(cfg.general.day_start.to_string(), "05:00");
        assert_eq!(app.selection.range.label(), range);
    }

    #[test]
    fn range_cycles_keep_pair_memory_from_every_start_position() {
        let pairs = [
            ["today", "24h"],
            ["week", "7d"],
            ["month", "30d"],
            ["year", "12m"],
        ];
        let labels = [
            ["Today", "24h"],
            ["Week", "7 days"],
            ["Month", "30 days"],
            ["Year", "12 months"],
        ];
        let range_labels = [
            ["Today", "24h"],
            ["Week", "7d"],
            ["Month", "30d"],
            ["Year", "12m"],
        ];

        for (start_group, pair) in pairs.iter().enumerate() {
            for (start_mode, start) in pair.iter().enumerate() {
                for delta in [-1_isize, 1] {
                    let mut cfg = Config::default();
                    cfg.ui.range = (*start).into();
                    let mut app = App::new(cfg, false);
                    app.page = Page::Summary;
                    let mut modes = [false; 4];
                    modes[start_group] = start_mode == 1;

                    for step in 1..=4 {
                        let code = if delta < 0 {
                            KeyCode::Left
                        } else {
                            KeyCode::Right
                        };
                        assert!(matches!(key(&mut app, code), Effect::Query));
                        let group = (start_group as isize + delta * step).rem_euclid(4) as usize;
                        assert_eq!(
                            app.selection.range.label(),
                            labels[group][modes[group] as usize],
                            "start={start} delta={delta} step={step}"
                        );

                        if step < 4 {
                            assert!(matches!(key(&mut app, KeyCode::Up), Effect::Query));
                            modes[group] = !modes[group];
                            assert!(modes[group]);
                        }
                        assert_eq!(
                            app.selection.range_labels(),
                            std::array::from_fn(|i| range_labels[i][modes[i] as usize]),
                            "memory after start={start} delta={delta} step={step}"
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn range_keys_cover_pairs_memory_legacy_ranges_custom_and_grain() {
        let label = |app: &App| app.selection.range.label();
        let mut app = App::new(Config::default(), false);
        key(&mut app, KeyCode::Char('1'));
        assert_eq!(label(&app), "Today");

        for (calendar, rolling) in [
            ("Today", "24h"),
            ("Week", "7 days"),
            ("Month", "30 days"),
            ("Year", "12 months"),
        ] {
            assert_eq!(label(&app), calendar);
            assert!(matches!(key(&mut app, KeyCode::Up), Effect::Query));
            assert_eq!(label(&app), rolling);
            assert!(matches!(key(&mut app, KeyCode::Down), Effect::Query));
            assert_eq!(label(&app), calendar);
            assert!(matches!(key(&mut app, KeyCode::Up), Effect::Query));
            assert_eq!(label(&app), rolling);
            assert!(matches!(key(&mut app, KeyCode::Right), Effect::Query));
        }
        assert_eq!(label(&app), "24h");
        key(&mut app, KeyCode::Left);
        assert_eq!(label(&app), "12 months");

        let mut cfg = Config::default();
        cfg.ui.range = "7d".into();
        assert_eq!(label(&App::new(cfg, false)), "7 days");

        for (key_code, expected) in [(KeyCode::Left, "Week"), (KeyCode::Right, "Month")] {
            let mut cfg = Config::default();
            cfg.ui.range = "12w".into();
            let mut legacy = App::new(cfg, false);
            assert_eq!(label(&legacy), "12 weeks");
            key(&mut legacy, KeyCode::Up);
            key(&mut legacy, KeyCode::Down);
            assert_eq!(label(&legacy), "12 weeks");
            key(&mut legacy, key_code);
            assert_eq!(label(&legacy), expected);
        }

        let custom = |app: &mut App| {
            key(app, KeyCode::Char('c'));
            for value in "2026-01-01..2026-01-02".chars() {
                key(app, KeyCode::Char(value));
            }
            key(app, KeyCode::Enter);
            assert_eq!(label(app), "Custom");
        };
        let mut app = App::new(Config::default(), false);
        custom(&mut app);
        key(&mut app, KeyCode::Up);
        key(&mut app, KeyCode::Down);
        assert_eq!(label(&app), "Custom");
        key(&mut app, KeyCode::Left);
        assert_eq!(label(&app), "Week");
        custom(&mut app);
        key(&mut app, KeyCode::Right);
        assert_eq!(label(&app), "Month");

        let grain = app.selection.grain;
        assert!(matches!(key(&mut app, KeyCode::Char('g')), Effect::Query));
        assert_eq!(app.page, Page::Trend);
        assert_eq!(app.selection.grain, (grain + 1) % Ui::GRAINS.len());
    }
}
