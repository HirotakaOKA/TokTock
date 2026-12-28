use crate::clock::Zone;
use crate::{
    aggregate::{
        self, Bucket, CalendarStart, Filter, Granularity, Group, Period, Row, Totals, Window,
    },
    config::{Config, Ui},
    domain::Provider,
    report::{self, Summary},
};
use anyhow::{Context, Result, ensure};
use jiff::{SignedDuration as Duration, Timestamp, ToSpan, civil::Date};
use rusqlite::Connection;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Range {
    Preset(usize),
    Dates(Date, Date),
}

impl Range {
    pub fn parse(value: &str, tz: &Zone) -> Result<Self> {
        let (a, b) = value
            .split_once("..")
            .context("Enter dates as YYYY-MM-DD..YYYY-MM-DD.")?;
        let date = |s: &str| -> Result<Date> {
            let d =
                Date::strptime("%Y-%m-%d", s.trim()).context("Check the year, month and day.")?;
            ensure!((1..=9999).contains(&d.year()), "Use a year from 1 to 9999.");
            Ok(d)
        };
        let (a, b) = (date(a)?, date(b)?);
        let range = Self::Dates(a, b);
        Window::dates(a, b.tomorrow().context("invalid end")?, tz)
            .context("Check both dates. The range cannot exceed 3660 days.")?;
        Ok(range)
    }
    pub fn shift(&mut self, direction: isize) {
        let n = Ui::RANGES.len() as isize;
        let current = match self {
            Self::Preset(i) => *i as isize,
            Self::Dates(..) => 1,
        };
        *self = Self::Preset((current + direction).rem_euclid(n) as usize);
    }
    fn name(&self) -> Option<&'static str> {
        match self {
            Self::Preset(i) => Ui::RANGES.get(*i).copied(),
            Self::Dates(_, _) => None,
        }
    }
    pub fn label(&self) -> String {
        self.name()
            .map_or("Custom", |name| match name {
                "24h" => "24h",
                "7d" => "7 days",
                "30d" => "30 days",
                "12w" => "12 weeks",
                "12m" => "12 months",
                "today" => "Today",
                "week" => "Week",
                "month" => "Month",
                "year" => "Year",
                _ => "Custom",
            })
            .to_owned()
    }
    fn window(&self, now: Timestamp, cfg: &Config) -> Result<Window> {
        let tz = &cfg.general.timezone;
        let today = tz.local(now).date();
        let calendar = |p| Window::calendar(now, tz, p);
        match self {
            Self::Dates(a, b) => Window::dates(*a, b.tomorrow().context("invalid end")?, tz),
            Self::Preset(_) => match self.name().context("invalid range")? {
                "24h" => {
                    let floor = now - tz.elapsed_hour(now);
                    Window::new(
                        floor - Duration::from_hours(23),
                        floor + Duration::from_hours(1),
                    )
                }
                "7d" | "30d" => {
                    let days = if self.name() == Some("7d") { 6 } else { 29 };
                    Window::dates(today.checked_sub(days.days())?, today.tomorrow()?, tz)
                }
                "12w" => {
                    let week = calendar(Period::Week)?;
                    Window::dates(
                        tz.local(week.start).date().checked_sub(77.days())?,
                        tz.local(week.end).date(),
                        tz,
                    )
                }
                "12m" => {
                    let month = calendar(Period::Month)?;
                    Window::dates(
                        tz.local(month.start).date().checked_sub(11.months())?,
                        tz.local(month.end).date(),
                        tz,
                    )
                }
                "today" => configured_window(cfg, now, tz, Period::Today),
                "week" => configured_window(cfg, now, tz, Period::Week),
                "month" => configured_window(cfg, now, tz, Period::Month),
                "year" => configured_window(cfg, now, tz, Period::Year),
                _ => unreachable!(),
            },
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Selection {
    pub provider: Option<Provider>,
    pub model: Option<String>,
    pub range: Range,
    pub grain: usize,
    pub by: Group,
    range_memory: [bool; 4],
    pub activity: bool,
    pub activity_project: Option<String>,
}

impl Selection {
    const RANGE_PAIRS: [[&'static str; 2]; 4] = [
        ["today", "24h"],
        ["week", "7d"],
        ["month", "30d"],
        ["year", "12m"],
    ];
    const RANGE_LABELS: [[&'static str; 2]; 4] = [
        ["Today", "24h"],
        ["Week", "7d"],
        ["Month", "30d"],
        ["Year", "12m"],
    ];

    fn pair(name: &str) -> Option<(usize, bool)> {
        Self::RANGE_PAIRS
            .iter()
            .enumerate()
            .find_map(|(group, pair)| {
                pair.iter()
                    .position(|candidate| *candidate == name)
                    .map(|mode| (group, mode == 1))
            })
    }
    fn preset(name: &str) -> Range {
        Range::Preset(
            Ui::RANGES
                .iter()
                .position(|candidate| *candidate == name)
                .expect("range preset"),
        )
    }
    pub fn new(cfg: &Config) -> Self {
        let ui = &cfg.ui;
        let range = Range::Preset(
            Ui::RANGES
                .iter()
                .position(|v| *v == ui.range)
                .unwrap_or_else(|| {
                    Ui::RANGES
                        .iter()
                        .position(|v| *v == "today")
                        .expect("today range")
                }),
        );
        let mut range_memory = [false; 4];
        if let Some((group, rolling)) = range.name().and_then(Self::pair) {
            range_memory[group] = rolling;
        }
        Self {
            provider: match ui.provider.as_str() {
                "codex" => Some(Provider::Codex),
                "claude_code" => Some(Provider::ClaudeCode),
                _ => None,
            },
            model: None,
            range,
            grain: Ui::GRAINS
                .iter()
                .position(|v| *v == ui.granularity)
                .unwrap_or(0),
            by: match ui.share_by.as_str() {
                "provider" => Group::Provider,
                "agent" => Group::Agent,
                "project" => Group::Project,
                _ => Group::Model,
            },
            range_memory,
            activity: false,
            activity_project: None,
        }
    }
    pub(crate) fn apply_range(&mut self, defaults: &Self) {
        self.range = defaults.range.clone();
        if let Some((group, rolling)) = self.range.name().and_then(Self::pair) {
            self.range_memory[group] = rolling;
        }
    }
    pub fn range_labels(&self) -> [&'static str; 4] {
        let mut modes = self.range_memory;
        if let Some((group, rolling)) = self.range.name().and_then(Self::pair) {
            modes[group] = rolling;
        }
        std::array::from_fn(|group| Self::RANGE_LABELS[group][modes[group] as usize])
    }
    pub fn range_group(&self) -> Option<usize> {
        self.range
            .name()
            .and_then(Self::pair)
            .map(|(group, _)| group)
    }
    fn select_pair(&mut self, group: usize, rolling: bool) {
        self.range_memory[group] = rolling;
        self.range = Self::preset(Self::RANGE_PAIRS[group][rolling as usize]);
    }
    pub fn shift_range(&mut self, delta: isize) {
        if let Some((group, rolling)) = self.range.name().and_then(Self::pair) {
            self.range_memory[group] = rolling;
            let target = (group as isize + delta).rem_euclid(4) as usize;
            self.select_pair(target, self.range_memory[target]);
        } else {
            self.select_pair(if delta < 0 { 1 } else { 2 }, false);
        }
    }
    pub fn toggle_range(&mut self) -> bool {
        let Some((group, rolling)) = self.range.name().and_then(Self::pair) else {
            return false;
        };
        self.select_pair(group, !rolling);
        true
    }
    pub fn alternate_group(&mut self) {
        self.by = match self.by {
            Group::Model => Group::Provider,
            Group::Provider => Group::Agent,
            Group::Agent => Group::Project,
            Group::Project => Group::Model,
        }
    }
    pub fn next_provider(&mut self) {
        self.provider = match self.provider {
            None => Some(Provider::Codex),
            Some(Provider::Codex) => Some(Provider::ClaudeCode),
            Some(Provider::ClaudeCode) => None,
        };
        self.model = None;
    }
    pub fn next_model(&mut self, models: &[String]) {
        let next = self
            .model
            .as_ref()
            .and_then(|m| models.iter().position(|v| v == m))
            .map_or(0, |n| n + 1);
        self.model = models.get(next).cloned();
    }
}

fn configured_start(cfg: &Config, period: Period) -> Result<CalendarStart> {
    let start_hour = |value: &str| -> Result<u8> {
        let clock = value.rsplit_once(' ').map_or(value, |(_, clock)| clock);
        clock
            .strip_suffix(":00")
            .context("validated calendar start")?
            .parse()
            .context("validated calendar start")
    };
    Ok(match period {
        Period::Today => {
            let value = cfg.general.day_start.to_string();
            CalendarStart::Day {
                hour: start_hour(&value)?,
            }
        }
        Period::Week => {
            let value = cfg.general.week_start.to_string();
            let (weekday, _) = value.split_once(' ').context("validated calendar start")?;
            let weekday = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"]
                .iter()
                .position(|candidate| *candidate == weekday)
                .context("validated calendar start")? as u8;
            CalendarStart::Week {
                weekday,
                hour: start_hour(&value)?,
            }
        }
        Period::Month => {
            let value = cfg.general.month_start.to_string();
            let (day, _) = value.split_once(' ').context("validated calendar start")?;
            CalendarStart::Month {
                day: day.parse().context("validated calendar start")?,
                hour: start_hour(&value)?,
            }
        }
        Period::Year => {
            let value = cfg.general.year_start.to_string();
            let (date, _) = value.split_once(' ').context("validated calendar start")?;
            let (month, day) = date.split_once('-').context("validated calendar start")?;
            CalendarStart::Year {
                month: month.parse().context("validated calendar start")?,
                day: day.parse().context("validated calendar start")?,
                hour: start_hour(&value)?,
            }
        }
    })
}

fn configured_window(cfg: &Config, now: Timestamp, tz: &Zone, period: Period) -> Result<Window> {
    Window::calendar_start(now, tz, configured_start(cfg, period)?)
}

fn configured_series_start(
    cfg: &Config,
    period: Period,
    grain: Granularity,
) -> Result<Option<CalendarStart>> {
    let start = configured_start(cfg, period)?;
    Ok(match (start, grain) {
        (_, Granularity::Hour) => None,
        (CalendarStart::Day { hour }, Granularity::Day)
        | (CalendarStart::Week { hour, .. }, Granularity::Day)
        | (CalendarStart::Month { hour, .. }, Granularity::Day) => {
            Some(CalendarStart::Day { hour })
        }
        (start @ CalendarStart::Week { .. }, Granularity::Week)
        | (start @ CalendarStart::Month { .. }, Granularity::Month) => Some(start),
        (CalendarStart::Year { day, hour, .. }, Granularity::Month) => {
            Some(CalendarStart::Month { day, hour })
        }
        _ => None,
    })
}

#[derive(Debug)]
pub struct Dashboard {
    pub selection: Selection,
    pub summary: Summary,
    pub window: Window,
    pub grain: Granularity,
    pub series: Vec<Bucket>,
    pub trend: Totals,
    pub ranking: Vec<Row>,
    pub model_ranking: Vec<Row>,
    pub model_series: Vec<Vec<i64>>,
    pub models: Vec<String>,
    pub activity_days: Vec<Bucket>,
    pub activity_projects: Vec<String>,
}

// Non-negative totals were checked against the period sum before truncation.
fn limited_ranking(rows: &[Row], limit: usize, denominator: i64) -> Vec<Row> {
    let mut result: Vec<_> = rows.iter().take(limit).cloned().collect();
    if rows.len() > limit {
        let total: i64 = rows[limit..].iter().map(|row| row.total).sum();
        result.push(Row {
            name: "Other".into(),
            total,
            share: if denominator == 0 {
                0.0
            } else {
                total as f64 / denominator as f64
            },
            is_other: true,
        });
    }
    result
}

impl Dashboard {
    pub fn read(
        db: &Connection,
        cfg: &Config,
        selection: Selection,
        now: Timestamp,
    ) -> Result<Self> {
        let tz = &cfg.general.timezone;
        let filter = Filter {
            provider: selection.provider,
            model: selection.model.clone(),
            ..Filter::default()
        };
        let today_window = configured_window(cfg, now, tz, Period::Today)?;
        let week_window = configured_window(cfg, now, tz, Period::Week)?;
        let month_window = configured_window(cfg, now, tz, Period::Month)?;
        let summary = report::comparison(
            db,
            cfg,
            now,
            &filter,
            [today_window, week_window, month_window],
        )?;
        let window = selection.range.window(now, cfg)?;
        let span = window.end.duration_since(window.start);
        let automatic_grain = match selection.range.name() {
            Some("today") | Some("24h") => Granularity::Hour,
            Some("week") | Some("7d") | Some("month") | Some("30d") => Granularity::Day,
            Some("year") | Some("12m") => Granularity::Month,
            Some("12w") => Granularity::Week,
            _ if span <= Duration::from_hours(26) => Granularity::Hour,
            _ if span <= Duration::from_hours(24 * 62) => Granularity::Day,
            _ if span <= Duration::from_hours(24 * 120) => Granularity::Week,
            _ => Granularity::Month,
        };
        let grain = match Ui::GRAINS[selection.grain] {
            "hour" if span <= Duration::from_hours(24 * 60) => Granularity::Hour,
            "day" if span <= Duration::from_hours(24 * 1400) => Granularity::Day,
            "week" => Granularity::Week,
            "month" => Granularity::Month,
            _ => automatic_grain,
        };
        let calendar_period = match selection.range.name() {
            Some("today") => Some(Period::Today),
            Some("week") => Some(Period::Week),
            Some("month") => Some(Period::Month),
            Some("year") => Some(Period::Year),
            _ => None,
        };
        let origin = calendar_period
            .map(|period| configured_series_start(cfg, period, grain))
            .transpose()?
            .flatten();
        let series = if selection.range.name() == Some("24h") && grain == Granularity::Hour {
            aggregate::timeseries_24h(db, window, tz, &filter)?
        } else if let Some(origin) = origin {
            aggregate::timeseries_aligned(db, window, tz, &filter, grain, origin)?
        } else {
            aggregate::timeseries(db, window, tz, &filter, grain)?
        };
        let trend = aggregate::totals(db, window, &filter)?;
        let limit = match selection.by {
            Group::Provider => 2,
            Group::Agent => 3,
            Group::Model | Group::Project => cfg.ui.max_models,
        };
        let model_data = aggregate::model_timeseries(db, window, &filter, &series, limit.max(16))?;
        let model_total = model_data.rows.iter().try_fold(0_i64, |sum, row| {
            sum.checked_add(row.total).context("token sum overflow")
        })?;
        ensure!(
            model_total == trend.total,
            "model ranking does not match token total"
        );
        let model_ranking = limited_ranking(&model_data.rows, 16, trend.total);
        let model_series = model_data.buckets;
        let ranking = if selection.by == Group::Model {
            limited_ranking(&model_data.rows, limit, trend.total)
        } else {
            aggregate::breakdown(db, window, &filter, selection.by, limit)?
        };
        let models = db
            .prepare_cached(
                "SELECT model FROM usage WHERE (? IS NULL OR provider=?1)
                GROUP BY model ORDER BY MAX(time_ms) DESC,model LIMIT 100",
            )?
            .query_map([selection.provider.map(Provider::name)], |r| r.get(0))?
            .collect::<rusqlite::Result<Vec<String>>>()?;
        let (activity_days, activity_projects) = if selection.activity {
            let today = tz.local(now).date();
            let window = Window::dates(today.checked_sub(363.days())?, today.tomorrow()?, tz)?;
            let projects = aggregate::breakdown(db, window, &filter, Group::Project, 100)?
                .into_iter()
                .filter(|row| !row.is_other && row.name != "unknown")
                .map(|row| row.name)
                .collect();
            (
                aggregate::timeseries_project(
                    db,
                    window,
                    tz,
                    &filter,
                    Granularity::Day,
                    selection.activity_project.as_deref(),
                )?,
                projects,
            )
        } else {
            (Vec::new(), Vec::new())
        };
        Ok(Self {
            activity_days,
            activity_projects,
            summary,
            selection,
            window,
            grain,
            series,
            trend,
            ranking,
            model_ranking,
            model_series,
            models,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Home;
    #[test]
    fn range_sizes_and_custom_calendar_end() {
        let tz = &"Asia/Tokyo".parse().unwrap();
        let now = "2026-12-31T21:30:00Z".parse().unwrap();
        let dir = tempfile::tempdir().unwrap();
        let h = Home::at(dir.path().to_owned()).unwrap();
        let c = h.init().unwrap();
        let db = crate::db::writer(&h.database(&c).unwrap()).unwrap();
        let mut s = Selection::new(&c);
        for (i, n) in [24, 7, 30, 12, 12].into_iter().enumerate() {
            s.range = Range::Preset(i);
            let d = Dashboard::read(&db, &c, s.clone(), now).unwrap();
            assert_eq!(d.series.len(), n);
        }
        s.range = Range::parse("2024-02-28..2024-03-01", tz).unwrap();
        let d = Dashboard::read(&db, &c, s.clone(), now).unwrap();
        assert_eq!(d.series.len(), 3);
        assert!(Range::parse("2026-02-29..2026-03-01", tz).is_err());
        assert!(Range::parse("2026-12-05..2026-12-01", tz).is_err());
        assert!(Range::parse("2020-01-01..2040-01-01", tz).is_err());
    }
}
