use super::palette::Palette;
use crate::config::{Config, METRICS, Source, Ui};
use anyhow::Result;
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::{Frame, layout::Rect, style::Style};
use unicode_width::{UnicodeWidthChar, UnicodeWidthStr};

pub enum Action {
    None,
    Cancel,
    Save(Box<Config>),
    Quit,
}

pub struct Settings {
    draft: Config,
    focus: usize,
    edit: Option<Edit>,
    error: Option<String>,
}

struct Edit {
    input: Input,
    text: String,
    cursor: usize,
}

enum Input {
    Zone,
    DayStart,
    WeekStart,
    MonthStart,
    YearStart,
    LogoPeriod,
    LogoDuration,
    LogoJitter,
    Refresh,
    Collapse,
    Limit,
    DecimalPlaces,
    QuotaRefresh,
    QuotaHistory,
    QuotaWarning,
    QuotaCritical,
    WeeklyCap,
    FiveHourCap,
    PlanMinutes,
    DemandLookback,
    DemandHorizon,
    Folder(fn(&mut Config) -> &mut Source, usize),
    Database,
}

enum Control {
    Text(Input),
    Switch(fn(&mut Config) -> &mut bool, &'static str),
    Choice(fn(&mut Ui) -> &mut String, &'static [&'static str]),
    Metric(&'static str),
}

struct Row(&'static str, String, Control);

const GROUPS: [&str; 4] = ["General", "Visual", "Advanced", "Other"];

fn rows(cfg: &Config) -> Vec<Row> {
    grouped_rows(cfg).into_iter().flatten().collect()
}

fn grouped_rows(cfg: &Config) -> [Vec<Row>; 4] {
    use Control::{Choice, Metric, Switch, Text};
    use Input::*;
    let ui = &cfg.ui;
    macro_rules! switch {
        ($name:literal, $($field:ident).+, $hint:literal) => {
            Row(
                $name,
                if cfg.$($field).+ { "On" } else { "Off" }.into(),
                Switch(|c| &mut c.$($field).+, $hint),
            )
        };
    }
    macro_rules! choice {
        ($name:literal, $field:ident, $set:ident) => {
            Row(
                $name,
                label(&ui.$field).into(),
                Choice(|u| &mut u.$field, Ui::$set),
            )
        };
    }
    let general = vec![
        Row("Time zone", cfg.general.timezone.to_string(), Text(Zone)),
        Row(
            "Day start",
            cfg.general.day_start.to_string(),
            Text(DayStart),
        ),
        Row(
            "Week start",
            cfg.general.week_start.to_string(),
            Text(WeekStart),
        ),
        Row(
            "Month start",
            cfg.general.month_start.to_string(),
            Text(MonthStart),
        ),
        Row(
            "Year start",
            cfg.general.year_start.to_string(),
            Text(YearStart),
        ),
        switch!(
            "Collect Codex",
            collectors.codex.enabled,
            "Read Codex CLI logs"
        ),
        switch!(
            "Collect Claude Code",
            collectors.claude_code.enabled,
            "Read Claude Code logs"
        ),
        choice!("Start view", start_view, VIEWS),
        switch!(
            "Codex limits",
            quota.enabled,
            "Use Codex CLI online to read usage limits"
        ),
        switch!(
            "Codex account usage",
            quota.account_usage,
            "Use Codex CLI online to read account token totals"
        ),
    ];
    let mut advanced = vec![Row(
        "Refresh every (s)",
        cfg.general.refresh_interval_seconds.to_string(),
        Text(Refresh),
    )];
    for (name, source, access) in [
        (
            "Codex folder",
            &cfg.collectors.codex,
            (|c: &mut Config| &mut c.collectors.codex) as fn(&mut Config) -> &mut Source,
        ),
        (
            "Claude folder",
            &cfg.collectors.claude_code,
            |c: &mut Config| &mut c.collectors.claude_code,
        ),
    ] {
        for (i, path) in source.paths.iter().enumerate() {
            advanced.push(Row(
                name,
                path.to_string_lossy().into_owned(),
                Text(Folder(access, i)),
            ));
        }
        if source.paths.len() < 32 {
            let add = if source.paths.is_empty() {
                "Auto / + Add"
            } else {
                "+ Add"
            };
            advanced.push(Row(
                name,
                add.into(),
                Text(Folder(access, source.paths.len())),
            ));
        }
    }
    let mut visual = vec![
        switch!(
            "Show 7d limit",
            ui.show_weekly_limit,
            "Display the weekly limit"
        ),
        switch!(
            "Show 5h limit",
            ui.show_short_term_limit,
            "Display the short-term limit"
        ),
        switch!("Expand on hover", ui.hover_expand, "Show details on hover"),
        switch!(
            "Auto compact",
            ui.auto_compact,
            "Return to compact when idle"
        ),
        Row(
            "Collapse after (s)",
            ui.compact_after_seconds.to_string(),
            Text(Collapse),
        ),
    ];
    for id in METRICS {
        let order = ui.show_metrics.iter().position(|item| item == id);
        let value = order.map_or_else(|| "Hidden".into(), |i| format!("Shown #{}", i + 1));
        visual.push(Row(
            match id {
                "today" => "Today",
                "week" => "Week",
                "month" => "Month",
                _ => "Shares",
            },
            value,
            Metric(id),
        ));
    }
    advanced.extend([
        Row(
            "Quota refresh (s)",
            cfg.quota.refresh_interval_seconds.to_string(),
            Text(QuotaRefresh),
        ),
        Row(
            "Quota history (d)",
            cfg.quota.history_days.to_string(),
            Text(QuotaHistory),
        ),
        Row(
            "Quota warning (%)",
            cfg.quota.warning_percent.to_string(),
            Text(QuotaWarning),
        ),
        Row(
            "Quota critical (%)",
            cfg.quota.critical_percent.to_string(),
            Text(QuotaCritical),
        ),
        Row(
            "7d voluntary cap (%)",
            cfg.quota.weekly_cap_percent.to_string(),
            Text(WeeklyCap),
        ),
        Row(
            "5h voluntary cap (%)",
            cfg.quota.five_hour_cap_percent.to_string(),
            Text(FiveHourCap),
        ),
        switch!(
            "Adaptive forecast",
            quota.adaptive_forecast,
            "Use observed UTC weekday and hour patterns"
        ),
        Row(
            "Demand plan (min)",
            cfg.quota.plan_minutes.to_string(),
            Text(PlanMinutes),
        ),
        Row(
            "Demand lookback (min)",
            cfg.quota.demand_lookback_minutes.to_string(),
            Text(DemandLookback),
        ),
        Row(
            "Demand horizon (min)",
            cfg.quota.demand_horizon_minutes.to_string(),
            Text(DemandHorizon),
        ),
    ]);
    visual.extend([
        Row("Model limit", ui.max_models.to_string(), Text(Limit)),
        choice!("Group by", share_by, SHARES),
        choice!("Provider", provider, PROVIDERS),
        choice!("Trend range", range, RANGES),
        choice!("Trend interval", granularity, GRAINS),
        choice!("Units", units, UNITS),
        Row(
            "Decimal places",
            ui.decimal_places.to_string(),
            Text(DecimalPlaces),
        ),
        choice!("Theme", theme, THEMES),
        choice!("Border", border, BORDERS),
        choice!("Color depth", color, COLORS),
        switch!(
            "Animate logo",
            ui.animate_logo,
            "Play a pulse when entering a logo view"
        ),
        switch!(
            "Reduce motion",
            ui.logo_animation.reduced_motion,
            "Keep both logos still, even when looping"
        ),
        switch!(
            "Play on startup",
            ui.logo_animation.on_start,
            "Play on the first screen as well as on entry"
        ),
        switch!(
            "Loop logo",
            ui.logo_animation.r#loop,
            "Repeat the pulse in this view"
        ),
        switch!(
            "Animate unfocused",
            ui.logo_animation.animate_unfocused,
            "Keep the logo moving without window focus"
        ),
        Row(
            "Logo period (ms)",
            ui.logo_animation
                .period_ms
                .map_or("Auto".into(), |ms| ms.to_string()),
            Text(LogoPeriod),
        ),
        Row(
            "Logo duration (ms)",
            ui.logo_animation
                .duration_ms
                .map_or("Auto".into(), |ms| ms.to_string()),
            Text(LogoDuration),
        ),
        Row(
            "Logo jitter (%)",
            ui.logo_animation.jitter_percent.to_string(),
            Text(LogoJitter),
        ),
    ]);
    advanced.push(Row(
        "Database path",
        cfg.storage.path.to_string_lossy().into_owned(),
        Text(Database),
    ));
    let other = vec![
        switch!(
            "Diagnostic log",
            storage.diagnostic_log,
            "Save diagnostic logs"
        ),
        switch!(
            "Hide models in MCP",
            mcp.hide_models,
            "Hide model names in MCP responses"
        ),
        switch!(
            "Auto-download",
            update.auto_download,
            "Download updates from GitHub with gh"
        ),
    ];
    [general, visual, advanced, other]
}

fn label(value: &str) -> &str {
    match value {
        "dark" => "Dark",
        "light" => "Light",
        "mono" => "Monochrome",
        "compact" => "Compact",
        "summary" => "Overview",
        "trend" => "Trend",
        "models" => "Breakdown",
        "diagnostics" => "Diagnostics",
        "provider" => "Provider",
        "model" => "Model",
        "agent" => "Agent",
        "project" => "Project",
        "all" => "All",
        "codex" => "Codex",
        "claude_code" => "Claude Code",
        "24h" => "24h",
        "7d" => "7 days",
        "30d" => "30 days",
        "12w" => "12 weeks",
        "12m" => "12 months",
        "today" => "Today",
        "week" => "Week",
        "month" => "Month",
        "year" => "Year",
        "day" => "Day",
        "hour" => "Hour",
        "auto" => "Auto",
        "si" => "SI",
        "scientific" => "Scientific",
        "exact" => "Exact",
        "k" => "Thousands (K)",
        "m" => "Millions (M)",
        "rounded" => "Rounded",
        "plain" => "Plain",
        "ascii" => "ASCII",
        "truecolor" => "True color",
        _ => value,
    }
}

fn motion_time(value: &str) -> Result<Option<u32>> {
    let value = value.trim();
    if value.is_empty() || value.eq_ignore_ascii_case("auto") {
        return Ok(None);
    }
    Ok(Some(value.parse().map_err(|_| {
        anyhow::anyhow!("Use whole milliseconds, or Auto.")
    })?))
}

impl Input {
    fn apply(&self, cfg: &mut Config, value: &str) -> Result<()> {
        match self {
            Self::Zone => {
                cfg.general.timezone = value
                    .trim()
                    .parse()
                    .map_err(|_| anyhow::anyhow!("Unknown time zone. Try Asia/Tokyo."))?
            }
            Self::DayStart => cfg.general.day_start = value.parse().map_err(anyhow::Error::msg)?,
            Self::WeekStart => {
                cfg.general.week_start = value.parse().map_err(anyhow::Error::msg)?
            }
            Self::MonthStart => {
                cfg.general.month_start = value.parse().map_err(anyhow::Error::msg)?
            }
            Self::YearStart => {
                cfg.general.year_start = value.parse().map_err(anyhow::Error::msg)?
            }
            Self::LogoPeriod => cfg.ui.logo_animation.period_ms = motion_time(value)?,
            Self::LogoDuration => cfg.ui.logo_animation.duration_ms = motion_time(value)?,
            Self::LogoJitter => {
                cfg.ui.logo_animation.jitter_percent = value
                    .trim()
                    .parse()
                    .map_err(|_| anyhow::anyhow!("Use logo jitter from 0 to 100%."))?;
            }
            Self::Refresh => {
                cfg.general.refresh_interval_seconds = value.trim().parse().unwrap_or(0)
            }
            Self::Collapse => cfg.ui.compact_after_seconds = value.trim().parse().unwrap_or(0),
            Self::Limit => cfg.ui.max_models = value.trim().parse().unwrap_or(0),
            Self::DecimalPlaces => {
                cfg.ui.decimal_places = value
                    .trim()
                    .parse()
                    .map_err(|_| anyhow::anyhow!("Use 0 to 6 decimal places."))?;
            }
            Self::QuotaRefresh => {
                cfg.quota.refresh_interval_seconds = value.trim().parse().unwrap_or(0)
            }
            Self::QuotaHistory => cfg.quota.history_days = value.trim().parse().unwrap_or(0),
            Self::QuotaWarning => cfg.quota.warning_percent = value.trim().parse().unwrap_or(0),
            Self::QuotaCritical => cfg.quota.critical_percent = value.trim().parse().unwrap_or(0),
            Self::WeeklyCap | Self::FiveHourCap => {
                let cap = value
                    .trim()
                    .parse()
                    .map_err(|_| anyhow::anyhow!("Use 0 to 100 for voluntary caps."))?;
                if matches!(self, Self::WeeklyCap) {
                    cfg.quota.weekly_cap_percent = cap;
                } else {
                    cfg.quota.five_hour_cap_percent = cap;
                }
            }
            Self::PlanMinutes => {
                cfg.quota.plan_minutes = value
                    .trim()
                    .parse()
                    .map_err(|_| anyhow::anyhow!("Use 0 to 1440 minutes for the demand plan."))?;
            }
            Self::DemandLookback | Self::DemandHorizon => {
                let minutes = value
                    .trim()
                    .parse::<u16>()
                    .map_err(|_| anyhow::anyhow!("Use 15 to 1440 minutes for demand periods."))?;
                if !(15..=1440).contains(&minutes) {
                    anyhow::bail!("Use 15 to 1440 minutes for demand periods.");
                }
                if matches!(self, Self::DemandLookback) {
                    cfg.quota.demand_lookback_minutes = minutes;
                } else {
                    cfg.quota.demand_horizon_minutes = minutes;
                }
            }
            Self::Database => cfg.storage.path = value.into(),
            Self::Folder(access, index) => {
                let paths = &mut access(cfg).paths;
                if *index == paths.len() {
                    if !value.is_empty() {
                        paths.push(value.into());
                    }
                } else if value.is_empty() {
                    paths.remove(*index);
                } else {
                    paths[*index] = value.into();
                }
            }
        }
        cfg.validate()
    }
}

impl Edit {
    fn key(&mut self, key: KeyEvent) {
        let ctrl = key.modifiers == KeyModifiers::CONTROL;
        let previous = self.text[..self.cursor]
            .char_indices()
            .next_back()
            .map_or(0, |(i, _)| i);
        let next = self.cursor
            + self.text[self.cursor..]
                .chars()
                .next()
                .map_or(0, char::len_utf8);
        match key.code {
            KeyCode::Home => self.cursor = 0,
            KeyCode::End => self.cursor = self.text.len(),
            KeyCode::Left => self.cursor = previous,
            KeyCode::Right => self.cursor = next,
            KeyCode::Backspace => {
                self.text.drain(previous..self.cursor);
                self.cursor = previous;
            }
            KeyCode::Delete => {
                self.text.drain(self.cursor..next);
            }
            KeyCode::Char('u') if ctrl => {
                self.text.clear();
                self.cursor = 0;
            }
            KeyCode::Char(c) if !ctrl && !c.is_control() => {
                self.text.insert(self.cursor, c);
                self.cursor += c.len_utf8();
            }
            _ => {}
        }
    }
}

impl Settings {
    pub fn new(cfg: &Config) -> Self {
        Self {
            draft: cfg.clone(),
            focus: 0,
            edit: None,
            error: None,
        }
    }

    pub fn editing(&self) -> bool {
        self.edit.is_some()
    }

    pub fn key(&mut self, key: KeyEvent) -> Action {
        use KeyCode::*;
        self.error = None;
        let save = matches!(key.code, Char('s' | 'S')) && key.modifiers == KeyModifiers::CONTROL;
        let nav = match key.code {
            BackTab | Up => -1,
            Tab if key.modifiers.contains(KeyModifiers::SHIFT) => -1,
            Tab | Down => 1,
            _ => 0,
        };
        if let Some(edit) = &mut self.edit {
            if key.code == Esc {
                self.edit = None;
                return Action::None;
            }
            if !save && nav == 0 && key.code != Enter {
                edit.key(key);
                return Action::None;
            }
            let mut candidate = self.draft.clone();
            if let Err(e) = edit.input.apply(&mut candidate, &edit.text) {
                self.error = Some(e.to_string());
                return Action::None;
            }
            self.draft = candidate;
            self.edit = None;
            if key.code == Enter {
                return Action::None;
            }
        }
        if save || key.code == Char('s') {
            return Action::Save(Box::new(self.draft.clone()));
        }
        let mut items = rows(&self.draft);
        match key.code {
            Esc => return Action::Cancel,
            Char('q') => return Action::Quit,
            Home => self.focus = 0,
            End => self.focus = items.len() - 1,
            _ if nav != 0 => {
                self.focus = (self.focus as isize + nav).rem_euclid(items.len() as isize) as usize
            }
            Enter | Char(' ') | Left | Right => {
                let Row(_, mut value, control) = items.swap_remove(self.focus);
                let direction = if key.code == Left { -1 } else { 1 };
                match control {
                    Control::Text(input) => {
                        if matches!(key.code, Left | Right) {
                            return Action::None;
                        }
                        if let Input::Folder(access, index) = input
                            && index == access(&mut self.draft).paths.len()
                        {
                            value.clear();
                        }
                        self.edit = Some(Edit {
                            input,
                            cursor: value.len(),
                            text: value,
                        });
                    }
                    Control::Switch(access, _) => {
                        let flag = access(&mut self.draft);
                        *flag = match key.code {
                            Left => false,
                            Right => true,
                            _ => !*flag,
                        };
                    }
                    Control::Choice(access, choices) => {
                        let item = access(&mut self.draft.ui);
                        let pos = choices.iter().position(|v| v == item).unwrap();
                        let next = (pos as isize + direction).rem_euclid(choices.len() as isize);
                        *item = choices[next as usize].into();
                    }
                    Control::Metric(id) => {
                        let shown = &mut self.draft.ui.show_metrics;
                        if let Some(i) = shown.iter().position(|v| v == id) {
                            if matches!(key.code, Left | Right) {
                                let dest = i.saturating_add_signed(direction).min(shown.len() - 1);
                                shown.swap(i, dest);
                            } else if id != "model_share"
                                && shown.iter().filter(|s| *s != "model_share").count() == 1
                            {
                                self.error = Some("Keep at least one period visible.".into());
                            } else {
                                shown.remove(i);
                            }
                        } else if matches!(key.code, Enter | Char(' ')) {
                            shown.push(id.into());
                        }
                    }
                }
            }
            _ => {}
        }
        Action::None
    }
}

impl Row {
    fn hint(&self, narrow: bool) -> &'static str {
        match self.2 {
            Control::Text(Input::Zone) if narrow => "e.g. Asia/Tokyo",
            Control::Text(Input::Zone) => "Use an IANA name such as Asia/Tokyo",
            Control::Text(Input::DayStart) => "HH:00, for example 06:00",
            Control::Text(Input::WeekStart) => "Weekday HH:00, for example Mon 00:00",
            Control::Text(Input::MonthStart) => "DD HH:00, for example 01 00:00",
            Control::Text(Input::YearStart) => "MM-DD HH:00; February 29 is allowed",
            Control::Text(Input::LogoPeriod) if narrow => "Auto or loop interval",
            Control::Text(Input::LogoPeriod) => "Time between starts, Auto for no wait",
            Control::Text(Input::LogoDuration) if narrow => "Auto or pulse length",
            Control::Text(Input::LogoDuration) => "One pulse, Auto for the original timing",
            Control::Text(Input::LogoJitter) => "Vary wait and strength",
            Control::Text(Input::Refresh) => "2 to 3600 seconds",
            Control::Text(Input::Collapse) => "1 to 3600 seconds",
            Control::Text(Input::QuotaRefresh) => "30 to 3600 seconds",
            Control::Text(Input::QuotaHistory) => "Keep 1 to 3650 days",
            Control::Text(Input::DemandLookback) => "Measure pace over 15 to 1440 minutes",
            Control::Text(Input::DemandHorizon) => {
                "Preview usage 15 to 1440 minutes after the reading"
            }
            Control::Text(Input::QuotaWarning) => "1% to below critical",
            Control::Text(Input::QuotaCritical) => "Above warning to 100%",
            Control::Text(Input::WeeklyCap | Input::FiveHourCap) => "0 to 100% used",
            Control::Text(Input::PlanMinutes) => "0 disables, up to 1440",
            Control::Text(Input::DecimalPlaces) => "Use 0 to 6 decimal places",
            Control::Text(Input::Limit) => "1 to 50 models",
            Control::Text(Input::Database) if narrow => "DB relative *.sqlite3",
            Control::Text(Input::Database) => "Use a relative path such as data/usage.sqlite3",
            Control::Text(Input::Folder(..)) if narrow => "Full path or blank",
            Control::Text(Input::Folder(..)) => {
                "Use an absolute path. Clear to remove, or clear all for auto-detection."
            }
            Control::Metric(_) if narrow => "Enter Toggle  <> Move",
            Control::Metric(_) => "Enter Show/hide  Left/Right Reorder",
            Control::Switch(_, hint) if narrow && hint.width() > 20 => "Enter Toggle",
            Control::Switch(_, hint) => hint,
            Control::Choice(..) if narrow => "Left/Right Choose",
            Control::Choice(..) => "Left/Right Choose  Enter Next",
        }
    }
}

fn help(editing: bool, width: u16) -> &'static str {
    let options = if editing {
        [
            "Enter Apply  Esc Cancel  Ctrl+U Clear  Ctrl+S Save",
            "Enter Apply Esc Cancel Ctrl+U Clear",
            "Enter Apply Esc Cancel",
            "Enter OK Esc Back",
            "Enter Apply",
        ]
    } else {
        [
            "Up/Down/Tab Move  Enter Edit  s Save  Esc Back  q Quit",
            "Tab Move Enter Edit s Save Esc Back",
            "Enter Edit s Save Esc Back",
            "Tab Move Enter Edit s Save",
            "Enter Edit s Save",
        ]
    };
    options
        .into_iter()
        .find(|s| s.width() <= usize::from(width))
        .unwrap_or("Enter")
}

fn write(frame: &mut Frame, rect: Rect, text: &str, style: Style) {
    if rect.is_empty() {
        return;
    }
    let width = usize::from(rect.width);
    let clipped = text.width() > width;
    frame
        .buffer_mut()
        .set_stringn(rect.x, rect.y, text, width - usize::from(clipped), style);
    if clipped {
        frame
            .buffer_mut()
            .set_string(rect.right() - 1, rect.y, ">", style);
    }
}

fn wrap_error(text: &str, width: u16) -> Vec<&str> {
    let mut lines = Vec::new();
    let (mut start, mut used) = (0, 0);
    for (i, c) in text.char_indices() {
        let cells = c.width().unwrap_or(0);
        if used + cells > usize::from(width) && i > start {
            lines.push(&text[start..i]);
            start = i;
            used = 0;
        }
        used += cells;
    }
    lines.push(&text[start..]);
    lines
}

impl Edit {
    fn draw(&self, frame: &mut Frame, rect: Rect, p: Palette) {
        if rect.is_empty() {
            return;
        }
        let mut start = self.cursor;
        let reserve = if self.cursor == self.text.len() { 1 } else { 3 };
        let mut used = 0;
        let width = usize::from(rect.width);
        for (i, c) in self.text[..self.cursor].char_indices().rev() {
            let next = used + c.width().unwrap_or(0);
            if next + usize::from(i > 0) + reserve > width {
                break;
            }
            used = next;
            start = i;
        }
        let mut field = rect;
        if start > 0 && width > 1 {
            frame.buffer_mut().set_string(rect.x, rect.y, "<", p.accent);
            field.x += 1;
            field.width -= 1;
        }
        write(frame, field, &self.text[start..], p.base);
        let offset = self.text[start..self.cursor]
            .width()
            .min(usize::from(field.width) - 1);
        frame.set_cursor_position((field.x + offset as u16, field.y));
    }
}

impl Settings {
    pub fn draw(&self, frame: &mut Frame, area: Rect, p: Palette) {
        let area = area.intersection(frame.area());
        if area.is_empty() {
            return;
        }
        let groups = grouped_rows(&self.draft);
        let ends = groups.each_ref().map(|group| group.len());
        let items: Vec<_> = groups.into_iter().flatten().collect();
        let focus = self.focus;
        let row = &items[focus];
        let line = |y| Rect::new(area.x, y, area.width, 1);
        let narrow = area.width < 36;
        let stacked = narrow && area.height >= 2;
        let mut footer = area.bottom();
        let min_rows = if stacked { 2 } else { 1 };
        let hint = self.error.as_ref().map(|e| format!("! {e}"));
        if area.height > min_rows + 1 || (area.height > min_rows && hint.is_none()) {
            footer -= 1;
            write(
                frame,
                line(footer),
                help(self.editing(), area.width),
                p.muted,
            );
        }
        if footer > area.y + min_rows {
            if let Some(error) = &hint {
                let available = footer - area.y - min_rows;
                let lines = wrap_error(error, area.width);
                if lines.len() > usize::from(available) {
                    footer -= 1;
                    let message = match row.2 {
                        Control::Text(Input::Folder(..)) => "Absolute path",
                        Control::Metric(_) => "Show one period",
                        _ => row.hint(true),
                    };
                    write(frame, line(footer), &format!("! {message}"), p.error);
                } else {
                    for part in lines.iter().rev() {
                        footer -= 1;
                        write(frame, line(footer), part, p.error);
                    }
                }
            } else {
                footer -= 1;
                let hint = row.hint(row.hint(false).width() > usize::from(area.width));
                let index = format!("{}/{}  {}", focus + 1, items.len(), hint);
                let message = if index.width() <= usize::from(area.width) {
                    &index
                } else {
                    hint
                };
                write(frame, line(footer), message, p.secondary);
            }
        }
        let mut top = area.y;
        if footer.saturating_sub(top) >= min_rows + 3 {
            let active = ends
                .iter()
                .scan(0, |end, len| {
                    *end += len;
                    Some(*end)
                })
                .position(|end| focus < end)
                .unwrap();
            let tabs = GROUPS
                .iter()
                .enumerate()
                .map(|(i, name)| {
                    if i == active {
                        format!("[{name}]")
                    } else {
                        (*name).to_owned()
                    }
                })
                .collect::<Vec<_>>()
                .join("  ");
            let title = if tabs.width() <= usize::from(area.width) {
                tabs
            } else {
                format!("[{}]", GROUPS[active])
            };
            write(frame, line(top), &title, p.accent);
            top += 1;
        }
        let height = usize::from(footer - top);
        let count = (height / usize::from(min_rows)).min(items.len());
        let first = focus.saturating_sub(count / 2).min(items.len() - count);
        for (i, Row(name, value, _)) in items.iter().enumerate().skip(first).take(count) {
            let y = top + (i - first) as u16 * min_rows;
            let selected = i == focus;
            let mut label = line(y);
            let mut field = line(y);
            let split = if narrow { area.width / 2 } else { 22 };
            if stacked {
                field.y += 1;
                if area.width >= 24 {
                    field.x += 2;
                    field.width -= 2;
                }
            } else {
                label.width = split;
                field.x += split;
                field.width -= split;
            }
            let marker = if selected { ">" } else { " " };
            let style = if selected { p.selected } else { p.base };
            write(frame, label, &format!("{marker} {name}"), style);
            if selected && let Some(edit) = &self.edit {
                edit.draw(frame, field, p);
            } else {
                write(
                    frame,
                    field,
                    value,
                    if selected { p.accent } else { p.secondary },
                );
            }
        }
    }
}

#[cfg(test)]
mod group_tests;

#[cfg(test)]
mod tests {
    use super::*;
    use crossterm::event::KeyCode::*;
    use ratatui::{
        Terminal,
        backend::{Backend, TestBackend},
    };

    fn key(editor: &mut Settings, code: KeyCode) -> Action {
        editor.key(KeyEvent::new(code, KeyModifiers::NONE))
    }

    fn ctrl(editor: &mut Settings, ch: char) -> Action {
        editor.key(KeyEvent::new(Char(ch), KeyModifiers::CONTROL))
    }

    fn type_value(editor: &mut Settings, text: &str) {
        assert!(editor.editing());
        ctrl(editor, 'u');
        for c in text.chars() {
            assert!(matches!(key(editor, Char(c)), Action::None));
        }
    }

    fn render(editor: &Settings, width: u16, height: u16) -> String {
        let ui = Ui {
            theme: "mono".into(),
            border: "ascii".into(),
            ..Ui::default()
        };
        let mut term = Terminal::new(TestBackend::new(width + 2, height + 2)).unwrap();
        let area = Rect::new(1, 1, width, height);
        term.draw(|f| editor.draw(f, area, Palette::new(&ui)))
            .unwrap();
        if editor.editing() && !area.is_empty() {
            let pos = term.backend_mut().get_cursor_position().unwrap();
            assert!(area.contains(pos), "cursor {pos:?} outside {area:?}");
        }
        let buffer = term.backend().buffer();
        let mut text = String::new();
        for y in 0..height + 2 {
            let mut x = 0;
            while x < width + 2 {
                let symbol = buffer[(x, y)].symbol();
                if area.contains((x, y).into()) {
                    text.push_str(symbol);
                } else {
                    assert_eq!(symbol, " ");
                }
                x += symbol.width().max(1) as u16;
            }
            if y > 0 && y <= height {
                text.push('\n');
            }
        }
        text
    }

    fn focus(editor: &mut Settings, label: &str) {
        for _ in 0..100 {
            if render(editor, 58, 3).starts_with(&format!("> {label} ")) {
                return;
            }
            key(editor, Tab);
        }
        panic!("Cannot find {label}");
    }

    fn save(editor: &mut Settings) -> Box<Config> {
        let Action::Save(cfg) = key(editor, Char('s')) else {
            panic!("Cannot save")
        };
        cfg.validate().unwrap();
        cfg
    }

    #[test]
    fn invalid_edits_stay_open_and_cancel_does_not_save() {
        let original = Config::default();
        let mut editor = Settings::new(&original);
        key(&mut editor, Enter);
        type_value(&mut editor, "qs");
        assert!(matches!(ctrl(&mut editor, 's'), Action::None));
        let invalid = render(&editor, 48, 4);
        assert!(invalid.contains("! Unknown time zone") && invalid.contains("qs"));
        assert!(matches!(key(&mut editor, Esc), Action::None));
        assert!(!editor.editing());
        assert_eq!(*save(&mut editor), original);
        key(&mut editor, Enter);
        type_value(&mut editor, "UTC");
        key(&mut editor, Tab);
        focus(&mut editor, "Refresh every (s)");
        key(&mut editor, Enter);
        type_value(&mut editor, "1");
        key(&mut editor, Enter);
        assert!(render(&editor, 60, 4).contains("3600"));
        type_value(&mut editor, "60");
        let Action::Save(cfg) = ctrl(&mut editor, 's') else {
            panic!()
        };
        assert_eq!(cfg.general.timezone, "UTC".parse().unwrap());
        assert_eq!(cfg.general.refresh_interval_seconds, 60);
        assert_eq!(original, Config::default());
        assert!(matches!(key(&mut editor, Esc), Action::Cancel));
        assert!(matches!(key(&mut editor, Char('q')), Action::Quit));
    }

    #[test]
    fn retired_faces_are_ignored_but_unknown_keys_are_rejected() {
        for keys in [
            "extra_idle_emoji = ['x']",
            "scan_emoji = 'x'",
            "extra_idle_emoji = []\nscan_emoji = 'xx'",
        ] {
            let config: Config = toml::from_str(&format!("[ui]\n{keys}")).unwrap();
            assert_eq!(config.ui, Ui::default());
            assert!(!toml::to_string(&config).unwrap().contains("emoji"));
            assert!(toml::from_str::<Config>(&format!("[ui]\n{keys}\nscan_emoj = 'x'")).is_err());
        }
    }

    #[test]
    fn period_starts_edit_independently_and_share_toml_validation() {
        let mut editor = Settings::new(&Config::default());
        for (label, toml_key, invalid, valid) in [
            ("Day start", "day_start", "23:30", "23:00"),
            ("Week start", "week_start", "Funday 22:00", "Sun 22:00"),
            ("Month start", "month_start", "32 21:00", "31 21:00"),
            ("Year start", "year_start", "02-30 20:00", "02-29 20:00"),
        ] {
            focus(&mut editor, label);
            key(&mut editor, Enter);
            type_value(&mut editor, invalid);
            key(&mut editor, Enter);
            assert!(editor.editing() && editor.error.is_some());
            let whitespace = format!(" {valid} ");
            type_value(&mut editor, &whitespace);
            key(&mut editor, Enter);
            assert!(editor.editing() && editor.error.is_some());
            let raw = format!("[general]\n{toml_key}={whitespace:?}\n");
            assert!(
                toml::from_str::<Config>(&raw).is_err(),
                "accepted {toml_key}={whitespace:?}"
            );
            type_value(&mut editor, valid);
            key(&mut editor, Enter);
            assert!(!editor.editing());
        }

        let cfg = save(&mut editor);
        assert_eq!(cfg.general.day_start.to_string(), "23:00");
        assert_eq!(cfg.general.week_start.to_string(), "Sun 22:00");
        assert_eq!(cfg.general.month_start.to_string(), "31 21:00");
        assert_eq!(cfg.general.year_start.to_string(), "02-29 20:00");
        let raw = toml::to_string(&cfg).unwrap();
        assert_eq!(toml::from_str::<Config>(&raw).unwrap(), *cfg);
    }

    #[test]
    fn logo_timing_settings_validate_and_round_trip() {
        let old: Config = toml::from_str("[ui.logo_animation]\nloop = true").unwrap();
        assert!(old.ui.logo_animation.r#loop);
        assert_eq!(old.ui.logo_animation.period_ms, None);
        assert_eq!(old.ui.logo_animation.duration_ms, None);
        assert_eq!(old.ui.logo_animation.jitter_percent, 0);
        assert!(!old.ui.logo_animation.animate_unfocused);

        let mut editor = Settings::new(&old);
        focus(&mut editor, "Animate unfocused");
        key(&mut editor, Enter);
        for (label, invalid, valid) in [
            ("Logo period (ms)", "1200", "5000"),
            ("Logo duration (ms)", "99", "1500"),
            ("Logo jitter (%)", "101", "20"),
        ] {
            focus(&mut editor, label);
            key(&mut editor, Enter);
            type_value(&mut editor, invalid);
            key(&mut editor, Enter);
            assert!(editor.editing() && editor.error.is_some());
            type_value(&mut editor, valid);
            key(&mut editor, Enter);
            assert!(!editor.editing());
        }
        let cfg = save(&mut editor);
        let options = cfg.ui.logo_animation;
        assert!(options.animate_unfocused);
        assert_eq!(options.period_ms, Some(5000));
        assert_eq!(options.duration_ms, Some(1500));
        assert_eq!(options.jitter_percent, 20);
        let raw = toml::to_string(&cfg).unwrap();
        assert_eq!(toml::from_str::<Config>(&raw).unwrap(), *cfg);

        focus(&mut editor, "Logo period (ms)");
        key(&mut editor, Enter);
        type_value(&mut editor, "Auto");
        key(&mut editor, Enter);
        assert_eq!(save(&mut editor).ui.logo_animation.period_ms, None);
    }

    #[test]
    fn switch_and_choice_edits_cover_the_settings_screen() {
        let mut original = Config::default();
        assert_eq!(original.ui.range, "today");
        original.ui.range = "7d".into();
        let mut editor = Settings::new(&original);
        key(&mut editor, BackTab);
        assert!(render(&editor, 48, 3).contains("Auto-download"));
        assert!(!save(&mut editor).update.auto_download);
        key(&mut editor, Right);
        key(&mut editor, Right);
        assert!(save(&mut editor).update.auto_download);
        key(&mut editor, Left);
        for name in [
            "Collect Codex",
            "Collect Claude Code",
            "Start view",
            "Expand on hover",
            "Group by",
            "Provider",
            "Trend range",
            "Trend interval",
            "Units",
            "Theme",
            "Border",
            "Color depth",
            "Animate logo",
            "Reduce motion",
            "Play on startup",
            "Loop logo",
            "Diagnostic log",
            "Hide models in MCP",
        ] {
            focus(&mut editor, name);
            key(&mut editor, Enter);
        }
        for (name, value) in [("Collapse after (s)", "23"), ("Model limit", "16")] {
            focus(&mut editor, name);
            key(&mut editor, Enter);
            type_value(&mut editor, value);
            key(&mut editor, Enter);
        }
        let cfg = save(&mut editor);
        assert!(!cfg.collectors.codex.enabled && !cfg.collectors.claude_code.enabled);
        assert!(cfg.storage.diagnostic_log && cfg.mcp.hide_models && !cfg.update.auto_download);
        assert_eq!(
            cfg.ui,
            Ui {
                start_view: "summary".into(),
                hover_expand: false,
                compact_after_seconds: 23,
                max_models: 16,
                share_by: "provider".into(),
                provider: "codex".into(),
                range: "30d".into(),
                granularity: "hour".into(),
                units: "exact".into(),
                theme: "light".into(),
                border: "plain".into(),
                color: "truecolor".into(),
                animate_logo: false,
                logo_animation: crate::config::LogoAnimation {
                    reduced_motion: true,
                    on_start: false,
                    r#loop: true,
                    ..Default::default()
                },
                ..Ui::default()
            }
        );
    }

    #[test]
    fn rearrange_metrics_and_keep_one_period_visible() {
        let mut editor = Settings::new(&Config::default());
        focus(&mut editor, "Today");
        key(&mut editor, Right);
        assert_eq!(
            save(&mut editor).ui.show_metrics,
            ["week", "today", "month", "model_share"]
        );
        for name in ["Today", "Week", "Month"] {
            focus(&mut editor, name);
            key(&mut editor, Enter);
        }
        assert!(render(&editor, 44, 3).contains("! Keep at least one period visible."));
        assert_eq!(save(&mut editor).ui.show_metrics, ["month", "model_share"]);
        key(&mut editor, BackTab);
        key(&mut editor, Enter);
        key(&mut editor, Left);
        assert_eq!(
            save(&mut editor).ui.show_metrics,
            ["month", "week", "model_share"]
        );
    }

    #[test]
    fn folder_rows_preserve_separators_unicode_and_the_other_source() {
        let mut editor = Settings::new(&Config::default());
        let base = if cfg!(windows) {
            r"C:\TokTock-test"
        } else {
            "/TokTock-test"
        };
        let one = format!("{base}/qs;資料");
        let two = format!("{base}/二 番目");
        focus(&mut editor, "Codex folder");
        key(&mut editor, Enter);
        type_value(&mut editor, "relative");
        key(&mut editor, Enter);
        assert!(render(&editor, 48, 3).contains("! "));
        for width in [18, 23] {
            let screen = render(&editor, width, 5);
            assert!(screen.contains("> Codex folder"));
            assert!(screen.contains("! Absolute path"));
        }
        let error = render(&editor, 37, 7);
        assert!(
            error.contains("! ") && error.contains("relative"),
            "{error}"
        );
        type_value(&mut editor, &one);
        key(&mut editor, Enter);
        key(&mut editor, Down);
        key(&mut editor, Enter);
        type_value(&mut editor, &two);
        key(&mut editor, Enter);
        let cfg = save(&mut editor);
        assert_eq!(cfg.collectors.codex.paths.len(), 2);
        assert_eq!(cfg.collectors.codex.paths[0].to_str(), Some(one.as_str()));
        key(&mut editor, Up);
        key(&mut editor, Enter);
        type_value(&mut editor, "");
        key(&mut editor, Enter);
        focus(&mut editor, "Claude folder");
        key(&mut editor, Enter);
        type_value(&mut editor, &one);
        key(&mut editor, Enter);
        let cfg = save(&mut editor);
        assert_eq!(cfg.collectors.codex.paths.len(), 1);
        assert_eq!(cfg.collectors.codex.paths[0].to_str(), Some(two.as_str()));
        assert_eq!(
            cfg.collectors.claude_code.paths[0].to_str(),
            Some(one.as_str())
        );
    }

    #[test]
    fn narrow_editor_scrolls_to_caret_without_overwriting_parent() {
        let mut editor = Settings::new(&Config::default());
        focus(&mut editor, "Database path");
        key(&mut editor, Enter);
        type_value(&mut editor, "logs/q.sqlite3");
        key(&mut editor, Enter);
        assert!(render(&editor, 24, 3).contains("! DB"));
        type_value(&mut editor, "記録/日本語フォルダ/qs.sqlite3");
        for w in [0, 1, 2, 6, 17, 22, 35, 36, 37, 52, 80] {
            for h in 0..=6 {
                render(&editor, w, h);
            }
        }
        let tail = render(&editor, 19, 5);
        assert!(tail.contains("qs.sqlite3"));
        key(&mut editor, Home);
        assert!(render(&editor, 19, 5).contains("記録/日本語"));
        key(&mut editor, Right);
        key(&mut editor, Delete);
        key(&mut editor, Backspace);
        key(&mut editor, Char('新'));
        key(&mut editor, Enter);
        assert_eq!(
            save(&mut editor).storage.path.to_str(),
            Some("新/日本語フォルダ/qs.sqlite3")
        );
    }
}
