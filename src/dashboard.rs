use crate::clock::Zone;
use crate::{
    aggregate::{self, Bucket, Filter, Granularity, Group, Period, Row, Totals, Window},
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
        range
            .window(Timestamp::now(), tz)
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
    pub fn label(&self) -> String {
        match self {
            Self::Preset(i) => [
                "24h",
                "7 days",
                "30 days",
                "12 weeks",
                "12 months",
                "Today",
                "Week",
                "Month",
            ][*i]
                .to_string(),
            Self::Dates(_, _) => "Custom".to_string(),
        }
    }
    fn window(&self, now: Timestamp, tz: &Zone) -> Result<Window> {
        let today = tz.local(now).date();
        let calendar = |p| Window::calendar(now, tz, p);
        match self {
            Self::Dates(a, b) => Window::dates(*a, b.tomorrow().context("invalid end")?, tz),
            Self::Preset(i) => match Ui::RANGES[*i] {
                "24h" => {
                    let floor = now - tz.elapsed_hour(now);
                    Window::new(
                        floor - Duration::from_hours(23),
                        floor + Duration::from_hours(1),
                    )
                }
                "7d" | "30d" => {
                    let days = if Ui::RANGES[*i] == "7d" { 6 } else { 29 };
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
                "today" => calendar(Period::Today),
                "week" => calendar(Period::Week),
                "month" => calendar(Period::Month),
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
    pub period: Period,
    pub activity: bool,
    pub activity_project: Option<String>,
}

impl Selection {
    pub fn new(cfg: &Config) -> Self {
        let ui = &cfg.ui;
        Self {
            provider: match ui.provider.as_str() {
                "codex" => Some(Provider::Codex),
                "claude_code" => Some(Provider::ClaudeCode),
                _ => None,
            },
            model: None,
            range: Range::Preset(Ui::RANGES.iter().position(|v| *v == ui.range).unwrap_or(1)),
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
            period: Period::Week,
            activity: false,
            activity_project: None,
        }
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
    pub fn shift_period(&mut self, delta: isize) {
        let periods = [Period::Today, Period::Week, Period::Month];
        let i = periods.iter().position(|v| *v == self.period).unwrap() as isize;
        self.period = periods[(i + delta).rem_euclid(3) as usize];
    }
}

#[derive(Debug)]
pub struct Dashboard {
    pub selection: Selection,
    pub summary: Summary,
    pub window: Window,
    pub grain: Granularity,
    pub series: Vec<Bucket>,
    pub trend: Totals,
    pub mix: Totals,
    pub weekly: Vec<Row>,
    pub ranking: Vec<Row>,
    pub models: Vec<String>,
    pub activity_days: Vec<Bucket>,
    pub activity_projects: Vec<String>,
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
        let summary = report::summary(db, cfg, now, &filter)?;
        let window = selection.range.window(now, tz)?;
        let span = window.end.duration_since(window.start);
        let grain = match Ui::GRAINS[selection.grain] {
            "hour" if span <= Duration::from_hours(24 * 60) => Granularity::Hour,
            "day" if span <= Duration::from_hours(24 * 1400) => Granularity::Day,
            "week" => Granularity::Week,
            "month" => Granularity::Month,
            _ if span <= Duration::from_hours(26) => Granularity::Hour,
            _ if span <= Duration::from_hours(24 * 62) => Granularity::Day,
            _ if span <= Duration::from_hours(24 * 120) => Granularity::Week,
            _ => Granularity::Month,
        };
        let series = aggregate::timeseries(db, window, tz, &filter, grain)?;
        let trend = aggregate::totals(db, window, &filter)?;
        let mix = match selection.period {
            Period::Today => summary.today,
            Period::Week => summary.week,
            Period::Month => summary.month,
        };
        let groups = |period, limit| {
            aggregate::breakdown(
                db,
                Window::calendar(now, tz, period)?,
                &filter,
                selection.by,
                limit,
            )
        };
        let limit = match selection.by {
            Group::Provider => 2,
            Group::Agent => 3,
            Group::Model | Group::Project => cfg.ui.max_models,
        };
        let weekly = match selection.by {
            Group::Model => summary.week_by_model.clone(),
            Group::Provider => summary.week_by_provider.clone(),
            Group::Agent | Group::Project => groups(Period::Week, limit.max(2))?,
        };
        let ranking = if selection.period == Period::Week && limit >= 2 {
            weekly.clone()
        } else {
            groups(selection.period, limit)?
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
            mix,
            weekly,
            ranking,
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
