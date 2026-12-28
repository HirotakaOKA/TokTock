use crate::clock::Zone;
use crate::domain::Provider;
use anyhow::{Context, Result, bail, ensure};
use serde::{Deserialize, Serialize};
use std::{
    env, fmt,
    fs::{self, File, OpenOptions},
    io::{ErrorKind, Read, Write},
    path::{Component, Path, PathBuf},
    str::FromStr,
};

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Config {
    pub general: General,
    pub collectors: Collectors,
    pub ui: Ui,
    pub storage: Storage,
    pub mcp: Mcp,
    pub update: Update,
    #[serde(skip_serializing_if = "Quota::is_default")]
    pub quota: Quota,
}

#[derive(Debug, Clone, Copy, Eq, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Quota {
    pub enabled: bool,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub account_usage: bool,
    pub refresh_interval_seconds: u64,
    pub history_days: u16,
    pub warning_percent: u8,
    pub critical_percent: u8,
    #[serde(skip_serializing_if = "Quota::uncapped")]
    pub weekly_cap_percent: u8,
    #[serde(skip_serializing_if = "Quota::uncapped")]
    pub five_hour_cap_percent: u8,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub adaptive_forecast: bool,
    #[serde(skip_serializing_if = "Quota::no_plan")]
    pub plan_minutes: u16,
    pub demand_lookback_minutes: u16,
    pub demand_horizon_minutes: u16,
}

impl Default for Quota {
    fn default() -> Self {
        Self {
            enabled: false,
            account_usage: false,
            refresh_interval_seconds: 300,
            history_days: 30,
            warning_percent: 70,
            critical_percent: 90,
            weekly_cap_percent: 100,
            five_hour_cap_percent: 100,
            adaptive_forecast: false,
            plan_minutes: 0,
            demand_lookback_minutes: 360,
            demand_horizon_minutes: 360,
        }
    }
}

impl Quota {
    fn no_plan(value: &u16) -> bool {
        *value == 0
    }

    fn uncapped(value: &u8) -> bool {
        *value == 100
    }

    pub fn online(self) -> bool {
        self.enabled || self.account_usage
    }

    fn is_default(&self) -> bool {
        *self == Self::default()
    }
}

fn two_digits(value: &str) -> Option<u8> {
    let bytes = value.as_bytes();
    if bytes.len() != 2 || !bytes.iter().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    Some((bytes[0] - b'0') * 10 + bytes[1] - b'0')
}

fn start_hour(value: &str) -> Option<u8> {
    let (hour, minute) = value.split_once(':')?;
    let hour = two_digits(hour)?;
    (minute == "00" && hour <= 23).then_some(hour)
}

const WEEKDAYS: [&str; 7] = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];

#[derive(Debug, Clone, Copy, Eq, PartialEq, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct DayStart(u8);

impl FromStr for DayStart {
    type Err = String;

    fn from_str(value: &str) -> std::result::Result<Self, Self::Err> {
        start_hour(value)
            .map(Self)
            .ok_or_else(|| "Use HH:00 from 00:00 to 23:00.".into())
    }
}

impl fmt::Display for DayStart {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:02}:00", self.0)
    }
}

#[derive(Debug, Clone, Copy, Eq, PartialEq, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct WeekStart {
    weekday: u8,
    hour: u8,
}

impl FromStr for WeekStart {
    type Err = String;

    fn from_str(value: &str) -> std::result::Result<Self, Self::Err> {
        let (weekday, hour) = value
            .split_once(' ')
            .ok_or_else(|| "Use a weekday and hour such as Mon 00:00.".to_owned())?;
        let weekday = WEEKDAYS
            .iter()
            .position(|candidate| *candidate == weekday)
            .ok_or_else(|| "Use a weekday and hour such as Mon 00:00.".to_owned())?;
        let hour = start_hour(hour)
            .ok_or_else(|| "Use a weekday and hour such as Mon 00:00.".to_owned())?;
        Ok(Self {
            weekday: weekday as u8,
            hour,
        })
    }
}

impl fmt::Display for WeekStart {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} {:02}:00", WEEKDAYS[self.weekday as usize], self.hour)
    }
}

#[derive(Debug, Clone, Copy, Eq, PartialEq, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct MonthStart {
    day: u8,
    hour: u8,
}

impl FromStr for MonthStart {
    type Err = String;

    fn from_str(value: &str) -> std::result::Result<Self, Self::Err> {
        let (day, hour) = value
            .split_once(' ')
            .ok_or_else(|| "Use a day and hour such as 01 00:00.".to_owned())?;
        let day = two_digits(day)
            .filter(|day| (1..=31).contains(day))
            .ok_or_else(|| "Use a day and hour such as 01 00:00.".to_owned())?;
        let hour =
            start_hour(hour).ok_or_else(|| "Use a day and hour such as 01 00:00.".to_owned())?;
        Ok(Self { day, hour })
    }
}

impl fmt::Display for MonthStart {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:02} {:02}:00", self.day, self.hour)
    }
}

#[derive(Debug, Clone, Copy, Eq, PartialEq, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct YearStart {
    month: u8,
    day: u8,
    hour: u8,
}

impl FromStr for YearStart {
    type Err = String;

    fn from_str(value: &str) -> std::result::Result<Self, Self::Err> {
        let problem = || "Use a valid month, day and hour such as 01-01 00:00.".to_owned();
        let (date, hour) = value.split_once(' ').ok_or_else(problem)?;
        let (month, day) = date.split_once('-').ok_or_else(problem)?;
        let month = two_digits(month)
            .filter(|month| (1..=12).contains(month))
            .ok_or_else(problem)?;
        let maximum = [31, 29, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31][usize::from(month - 1)];
        let day = two_digits(day)
            .filter(|day| (1..=maximum).contains(day))
            .ok_or_else(problem)?;
        let hour = start_hour(hour).ok_or_else(problem)?;
        Ok(Self { month, day, hour })
    }
}

impl fmt::Display for YearStart {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:02}-{:02} {:02}:00", self.month, self.day, self.hour)
    }
}

macro_rules! string_start {
    ($kind:ty) => {
        impl TryFrom<String> for $kind {
            type Error = String;

            fn try_from(value: String) -> std::result::Result<Self, Self::Error> {
                value.parse()
            }
        }

        impl From<$kind> for String {
            fn from(value: $kind) -> Self {
                value.to_string()
            }
        }
    };
}

string_start!(DayStart);
string_start!(WeekStart);
string_start!(MonthStart);
string_start!(YearStart);

#[derive(Debug, Clone, Eq, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct General {
    pub timezone: Zone,
    pub day_start: DayStart,
    pub week_start: WeekStart,
    pub month_start: MonthStart,
    pub year_start: YearStart,
    pub refresh_interval_seconds: u64,
}

impl Default for General {
    fn default() -> Self {
        Self {
            timezone: "Asia/Tokyo".parse().expect("bundled time zone"),
            day_start: DayStart(0),
            week_start: WeekStart {
                weekday: 0,
                hour: 0,
            },
            month_start: MonthStart { day: 1, hour: 0 },
            year_start: YearStart {
                month: 1,
                day: 1,
                hour: 0,
            },
            refresh_interval_seconds: 15,
        }
    }
}

#[derive(Debug, Clone, Eq, PartialEq, Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Collectors {
    pub codex: Source,
    pub claude_code: Source,
}

#[derive(Debug, Clone, Eq, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Source {
    pub enabled: bool,
    pub paths: Vec<PathBuf>,
}

impl Default for Source {
    fn default() -> Self {
        Self {
            enabled: true,
            paths: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, Eq, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Storage {
    pub path: PathBuf,
    pub diagnostic_log: bool,
}

impl Default for Storage {
    fn default() -> Self {
        Self {
            path: "data/usage.sqlite3".into(),
            diagnostic_log: false,
        }
    }
}

#[derive(Debug, Clone, Eq, PartialEq, Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Mcp {
    pub hide_models: bool,
}

#[derive(Debug, Clone, Eq, PartialEq, Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Update {
    pub auto_download: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Ui {
    pub theme: String,
    pub start_view: String,
    pub hover_expand: bool,
    pub auto_compact: bool,
    #[serde(skip_serializing_if = "is_true")]
    pub animate_logo: bool,
    #[serde(skip_serializing_if = "is_true")]
    pub show_weekly_limit: bool,
    #[serde(skip_serializing_if = "is_true")]
    pub show_short_term_limit: bool,
    pub compact_after_seconds: u64,
    pub show_metrics: Vec<String>,
    pub max_models: usize,
    pub share_by: String,
    pub provider: String,
    pub range: String,
    pub granularity: String,
    pub units: String,
    pub decimal_places: u8,
    pub border: String,
    pub color: String,
    // Accept retired keys without retaining or serializing their contents.
    #[serde(
        rename = "extra_idle_emoji",
        skip_serializing,
        deserialize_with = "discard"
    )]
    pub legacy_idle: (),
    #[serde(rename = "scan_emoji", skip_serializing, deserialize_with = "discard")]
    pub legacy_scan: (),
    #[serde(skip_serializing_if = "LogoAnimation::is_default")]
    pub logo_animation: LogoAnimation,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct LogoAnimation {
    pub enabled: bool,
    pub on_start: bool,
    pub r#loop: bool,
    pub reduced_motion: bool,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub animate_unfocused: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub period_ms: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub duration_ms: Option<u32>,
    #[serde(skip_serializing_if = "LogoAnimation::no_jitter")]
    pub jitter_percent: u8,
    pub fps: u8,
    pub renderer: LogoRenderer,
    #[serde(deserialize_with = "Pulse::read::<true, _>")]
    pub compact: Pulse,
    #[serde(deserialize_with = "Pulse::read::<false, _>")]
    pub expanded: Pulse,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LogoRenderer {
    Auto,
    Existing,
    HalfBlock,
}

impl Default for LogoAnimation {
    fn default() -> Self {
        Self {
            enabled: true,
            on_start: true,
            r#loop: false,
            reduced_motion: false,
            animate_unfocused: false,
            period_ms: None,
            duration_ms: None,
            jitter_percent: 0,
            fps: 24,
            renderer: LogoRenderer::Auto,
            compact: Pulse::defaults(true),
            expanded: Pulse::defaults(false),
        }
    }
}

impl LogoAnimation {
    fn is_default(&self) -> bool {
        *self == Self::default()
    }

    fn no_jitter(value: &u8) -> bool {
        *value == 0
    }

    fn validate(self) -> Result<()> {
        ensure!(
            (20..=30).contains(&self.fps),
            "Choose a logo speed of 20 to 30 frames per second."
        );
        self.compact.validate(true)?;
        self.expanded.validate(false)?;
        ensure!(
            self.duration_ms.is_none_or(|ms| ms >= 100),
            "Use a logo duration of at least 100 ms, or Auto."
        );
        let longest = self
            .duration_ms
            .unwrap_or_else(|| self.compact.length_ms(2).max(self.expanded.length_ms(7)));
        ensure!(
            self.period_ms.is_none_or(|ms| ms >= longest),
            "The logo period must be at least {longest} ms for the current duration."
        );
        ensure!(
            self.jitter_percent <= 100,
            "Use logo jitter from 0 to 100%."
        );
        Ok(())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct Pulse {
    pub scale_amplitude: f32,
    pub character_delay_ms: u16,
    pub character_duration_ms: u16,
    pub shadow_enabled: bool,
    pub vertical_amplitude: f32,
}

impl Pulse {
    pub fn length_ms(self, letters: u32) -> u32 {
        u32::from(self.character_duration_ms) + u32::from(self.character_delay_ms) * (letters - 1)
    }

    fn defaults(compact: bool) -> Self {
        Self {
            scale_amplitude: if compact { 0.10 } else { 0.08 },
            character_delay_ms: if compact { 140 } else { 90 },
            character_duration_ms: if compact { 650 } else { 750 },
            shadow_enabled: true,
            vertical_amplitude: 0.0,
        }
    }

    // Partial TOML tables inherit the defaults for their own wordmark.
    fn read<'de, const COMPACT: bool, D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Overrides {
            scale_amplitude: Option<f32>,
            character_delay_ms: Option<u16>,
            character_duration_ms: Option<u16>,
            shadow_enabled: Option<bool>,
            vertical_amplitude: Option<f32>,
        }
        let v = Overrides::deserialize(d)?;
        let p = Self::defaults(COMPACT);
        Ok(Self {
            scale_amplitude: v.scale_amplitude.unwrap_or(p.scale_amplitude),
            character_delay_ms: v.character_delay_ms.unwrap_or(p.character_delay_ms),
            character_duration_ms: v.character_duration_ms.unwrap_or(p.character_duration_ms),
            shadow_enabled: v.shadow_enabled.unwrap_or(p.shadow_enabled),
            vertical_amplitude: v.vertical_amplitude.unwrap_or(p.vertical_amplitude),
        })
    }

    fn validate(self, compact: bool) -> Result<()> {
        ensure!(
            (0.0..=if compact { 0.15 } else { 0.08 }).contains(&self.scale_amplitude),
            "Choose a logo scale amplitude of 0 to 0.15 for TT or 0 to 0.08 for TOKTOCK."
        );
        ensure!(
            (0.0..=if compact { 0.0 } else { 0.8 }).contains(&self.vertical_amplitude),
            "Use zero vertical motion for TT and 0 to 0.8 cells for TOKTOCK."
        );
        ensure!(
            (50..=500).contains(&self.character_delay_ms)
                && (300..=3000).contains(&self.character_duration_ms),
            "Use a logo delay of 50 to 500 ms and a duration of 300 to 3000 ms."
        );
        Ok(())
    }
}

fn is_true(value: &bool) -> bool {
    *value
}

pub const METRICS: [&str; 4] = ["today", "week", "month", "model_share"];

impl Default for Ui {
    fn default() -> Self {
        Self {
            theme: "dark".into(),
            start_view: "compact".into(),
            hover_expand: true,
            auto_compact: false,
            animate_logo: true,
            show_weekly_limit: true,
            show_short_term_limit: true,
            logo_animation: LogoAnimation::default(),
            compact_after_seconds: 8,
            show_metrics: METRICS.map(str::to_owned).to_vec(),
            max_models: 5,
            share_by: "model".into(),
            provider: "all".into(),
            range: "today".into(),
            granularity: "auto".into(),
            units: "si".into(),
            decimal_places: 2,
            border: "rounded".into(),
            color: "auto".into(),
            legacy_idle: (),
            legacy_scan: (),
        }
    }
}

impl Ui {
    pub const THEMES: &'static [&'static str] = &["dark", "light", "mono"];
    pub const VIEWS: &'static [&'static str] =
        &["compact", "summary", "trend", "models", "diagnostics"];
    pub const SHARES: &'static [&'static str] = &["model", "provider", "agent", "project"];
    pub const PROVIDERS: &'static [&'static str] = &["all", "codex", "claude_code"];
    pub const RANGES: &'static [&'static str] = &[
        "24h", "7d", "30d", "12w", "12m", "today", "week", "month", "year",
    ];
    pub const GRAINS: &'static [&'static str] = &["auto", "hour", "day", "week", "month"];
    pub const UNITS: &'static [&'static str] = &["si", "exact", "scientific", "k", "m", "auto"];
    pub const BORDERS: &'static [&'static str] = &["rounded", "plain", "ascii"];
    pub const COLORS: &'static [&'static str] = &["auto", "truecolor", "256", "16", "mono"];
}

fn discard<'de, D: serde::Deserializer<'de>>(d: D) -> Result<(), D::Error> {
    serde::de::IgnoredAny::deserialize(d).map(|_| ())
}

fn local_source(path: &Path) -> bool {
    let valid = path.is_absolute() && valid_path_text(path);
    #[cfg(windows)]
    let valid = valid && crate::windows::local_drive(path);
    valid
}

fn valid_path_text(path: &Path) -> bool {
    path.to_str().is_some_and(|s| {
        !s.is_empty()
            && s.len() <= 4096
            && !s.chars().any(char::is_control)
            && !matches!(s.as_bytes(), [b'/' | b'\\', b'/' | b'\\', ..])
    })
}

impl Config {
    pub fn validate(&self) -> Result<()> {
        let ui = &self.ui;
        ui.logo_animation.validate()?;
        ensure!(
            (2..=3600).contains(&self.general.refresh_interval_seconds),
            "Refresh interval must be 2 to 3600 seconds."
        );
        ensure!(
            (1..=3600).contains(&ui.compact_after_seconds),
            "Choose a delay of 1 to 3600 seconds before returning to compact view."
        );
        ensure!(
            self.quota.weekly_cap_percent <= 100 && self.quota.five_hour_cap_percent <= 100,
            "Use 0 to 100 for voluntary quota caps."
        );
        ensure!((1..=50).contains(&ui.max_models), "Show 1 to 50 models.");
        ensure!(ui.decimal_places <= 6, "Use 0 to 6 decimal places.");
        ensure!(
            (30..=3600).contains(&self.quota.refresh_interval_seconds),
            "Refresh Codex limits every 30 to 3600 seconds."
        );
        ensure!(
            (1..=3650).contains(&self.quota.history_days),
            "Keep 1 to 3650 days of Codex limit history."
        );
        ensure!(
            self.quota.warning_percent > 0
                && self.quota.warning_percent < self.quota.critical_percent
                && self.quota.critical_percent <= 100,
            "Use 1 to 100 for quota thresholds. Warning must be lower than critical."
        );
        ensure!(
            self.quota.plan_minutes <= 1440,
            "Use 0 to 1440 minutes for the demand plan."
        );
        ensure!(
            (15..=1440).contains(&self.quota.demand_lookback_minutes)
                && (15..=1440).contains(&self.quota.demand_horizon_minutes),
            "Use 15 to 1440 minutes for demand chart periods."
        );
        ensure!(
            !ui.show_metrics.is_empty()
                && ui.show_metrics.len() <= 4
                && ui
                    .show_metrics
                    .iter()
                    .enumerate()
                    .all(|(i, item)| METRICS.contains(&item.as_str())
                        && !ui.show_metrics[..i].contains(item))
                && ui.show_metrics.iter().any(|item| item != "model_share"),
            "Select Today, Week or Month at least once. Remove duplicate metrics."
        );
        for (name, v, options) in [
            ("theme", &ui.theme, Ui::THEMES),
            ("start_view", &ui.start_view, Ui::VIEWS),
            ("share_by", &ui.share_by, Ui::SHARES),
            ("provider", &ui.provider, Ui::PROVIDERS),
            ("range", &ui.range, Ui::RANGES),
            ("granularity", &ui.granularity, Ui::GRAINS),
            ("units", &ui.units, Ui::UNITS),
            ("border", &ui.border, Ui::BORDERS),
            ("color", &ui.color, Ui::COLORS),
        ] {
            ensure!(
                options.contains(&v.as_str()),
                "Check the value of ui.{name}."
            );
        }
        for src in [&self.collectors.codex, &self.collectors.claude_code] {
            ensure!(
                src.paths.len() <= 32,
                "Use up to 32 log folders per provider."
            );
            for path in &src.paths {
                ensure!(
                    local_source(path)
                        && path.parent().is_some()
                        && !path.components().any(|c| matches!(c, Component::ParentDir))
                        && !path.is_file(),
                    "Absolute path required for the local log folder."
                );
            }
        }
        let path = &self.storage.path;
        ensure!(
            valid_path_text(path)
                && path.components().all(|c| matches!(c, Component::Normal(_)))
                && !["config", "updates", "logs"].iter().any(|x| path
                    .components()
                    .next()
                    .is_some_and(|c| c.as_os_str().eq_ignore_ascii_case(x)))
                && path.extension().is_some_and(|e| e == "sqlite3")
                && !path.to_string_lossy().contains(':'),
            "Use a relative database path such as data/usage.sqlite3."
        );
        Ok(())
    }
}

pub fn is_link(meta: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        meta.file_attributes() & 0x400 != 0
    }
    #[cfg(not(windows))]
    {
        meta.file_type().is_symlink()
    }
}

#[derive(Debug, Clone)]
pub struct Home(PathBuf);

impl Home {
    pub fn at(path: PathBuf) -> Result<Self> {
        let absolute = std::path::absolute(path)?;
        #[cfg(windows)]
        ensure!(
            crate::windows::local_drive(&absolute),
            "Choose a folder on a local drive."
        );
        Ok(Self(absolute))
    }
    pub fn detect(override_path: Option<PathBuf>) -> Result<Self> {
        match override_path {
            Some(p) => Self::at(p),
            None => Self::at(
                env::current_exe()?
                    .parent()
                    .context("Cannot find the folder containing TokTock.")?
                    .to_owned(),
            ),
        }
    }
    pub fn root(&self) -> &Path {
        &self.0
    }
    pub fn config_path(&self) -> PathBuf {
        self.0.join("config/config.toml")
    }

    pub fn local(&self, path: &Path) -> Result<PathBuf> {
        let mut current = self.0.clone();
        for part in path.components() {
            ensure!(
                matches!(part, Component::Normal(_)),
                "Choose a different storage location."
            );
            current.push(part);
            match fs::symlink_metadata(&current) {
                Ok(m) => ensure!(
                    !is_link(&m),
                    "Storage paths cannot contain links or junctions."
                ),
                Err(e) if e.kind() == ErrorKind::NotFound => {}
                Err(_) => bail!("Cannot access storage. Extract TokTock to a writable folder."),
            }
        }
        Ok(current)
    }
    pub fn database(&self, cfg: &Config) -> Result<PathBuf> {
        cfg.validate()?;
        self.local(&cfg.storage.path)
    }
    pub fn read(&self) -> Result<Config> {
        let path = self.local(Path::new("config/config.toml"))?;
        let file = match File::open(path) {
            Ok(f) => f,
            Err(e) if e.kind() == ErrorKind::NotFound => return Ok(Config::default()),
            Err(_) => bail!("Cannot open config/config.toml. Check read permissions."),
        };
        ensure!(
            file.metadata()?.is_file(),
            "config/config.toml must be a file."
        );
        let mut raw = String::new();
        file.take(262145)
            .read_to_string(&mut raw)
            .context("Save the settings file as UTF-8.")?;
        ensure!(raw.len() <= 262144, "Settings exceed 256 KiB.");
        let mut cfg:Config=toml::from_str(raw.trim_start_matches('\u{feff}')).map_err(|e| {
            let line=e.span().map_or(1,|s|raw.as_bytes()[..s.start.min(raw.len())].iter().filter(|&&b|b==b'\n').count()+1);
            anyhow::anyhow!("Cannot read config/config.toml near line {line}. Check the settings, values and time zone.")
        })?;
        // Fold the optional v2 spelling into the existing switch. Either opt-out wins.
        cfg.ui.animate_logo &= cfg.ui.logo_animation.enabled;
        cfg.ui.logo_animation.enabled = true;
        cfg.validate()?;
        Ok(cfg)
    }
    pub fn init(&self) -> Result<Config> {
        let config = self.read()?;
        if !self.config_path().try_exists()? {
            let path = self.config_path();
            let parent = path.parent().unwrap();
            fs::create_dir_all(parent).context(WRITABLE)?;
            let file = self.temp(&config)?;
            if let Err(e) = file.persist_noclobber(&path) {
                if e.error.kind() == ErrorKind::AlreadyExists {
                    return self.read();
                }
                bail!(WRITABLE)
            }
        }
        Ok(config)
    }
    fn temp(&self, cfg: &Config) -> Result<tempfile::NamedTempFile> {
        let path = self.local(Path::new("config/config.toml"))?;
        let mut file = tempfile::NamedTempFile::new_in(path.parent().unwrap()).context(WRITABLE)?;
        let text = toml::to_string_pretty(cfg)?;
        ensure!(
            text.len() <= 262144,
            "Settings exceed 256 KiB. Use fewer log folders."
        );
        file.write_all(text.as_bytes()).context(WRITABLE)?;
        file.as_file().sync_all().context(WRITABLE)?;
        Ok(file)
    }
    pub fn save(&self, cfg: &Config, expected: &Config) -> Result<()> {
        self.database(cfg)?;
        let _lock = self.lock("config/write.lock")?;
        ensure!(
            &self.read()? == expected,
            "Settings changed elsewhere. Reopen settings and try again."
        );
        self.temp(cfg)?
            .persist(self.config_path())
            .map_err(|_| anyhow::anyhow!(WRITABLE))?;
        Ok(())
    }
    pub fn lock(&self, name: &str) -> Result<File> {
        let path = self.local(Path::new(name))?;
        fs::create_dir_all(path.parent().unwrap()).context(WRITABLE)?;
        let file = OpenOptions::new()
            .create(true)
            .truncate(false)
            .read(true)
            .write(true)
            .open(path)
            .context(WRITABLE)?;
        file.try_lock()
            .context("Another operation is in progress. Try again when it finishes.")?;
        Ok(file)
    }
}

pub const WRITABLE: &str =
    "Cannot save. Check free space and extract TokTock to a writable folder.";

pub fn roots(cfg: &Config) -> Vec<(Provider, PathBuf)> {
    let home = env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" }).map(PathBuf::from);
    let mut result = Vec::new();
    for (p, source, variable, default, folder) in [
        (
            Provider::Codex,
            &cfg.collectors.codex,
            "CODEX_HOME",
            ".codex",
            "sessions",
        ),
        (
            Provider::ClaudeCode,
            &cfg.collectors.claude_code,
            "CLAUDE_CONFIG_DIR",
            ".claude",
            "projects",
        ),
    ] {
        if !source.enabled {
            continue;
        }
        if source.paths.is_empty() {
            let dir = env::var_os(variable)
                .filter(|v| !v.is_empty())
                .map(PathBuf::from)
                .or_else(|| home.as_ref().map(|p| p.join(default)));
            if let Some(base) = dir.filter(|base| local_source(base)) {
                result.push((p, base.join(folder)));
                let archive = base.join("archived_sessions");
                if p == Provider::Codex && archive.is_dir() {
                    result.push((p, archive));
                }
            }
        } else {
            result.extend(source.paths.iter().cloned().map(|path| (p, path)));
        }
    }
    // WalkDir preserves the spelling of its root, including mixed Windows separators.
    result
        .into_iter()
        .map(|(p, dir)| (p, dir.components().collect()))
        .collect()
}
