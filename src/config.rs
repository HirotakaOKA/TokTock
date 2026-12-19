use crate::clock::Zone;
use crate::domain::Provider;
use anyhow::{Context, Result, bail, ensure};
use serde::{Deserialize, Serialize};
use std::{
    env,
    fs::{self, File, OpenOptions},
    io::{ErrorKind, Read, Write},
    path::{Component, Path, PathBuf},
};

#[derive(Debug, Clone, Eq, PartialEq, Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Config {
    pub general: General,
    pub collectors: Collectors,
    pub ui: Ui,
    pub storage: Storage,
    pub mcp: Mcp,
    pub update: Update,
}

#[derive(Debug, Clone, Eq, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct General {
    pub timezone: Zone,
    pub refresh_interval_seconds: u64,
}

impl Default for General {
    fn default() -> Self {
        Self {
            timezone: "Asia/Tokyo".parse().expect("bundled time zone"),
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

#[derive(Debug, Clone, Eq, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Ui {
    pub theme: String,
    pub start_view: String,
    pub hover_expand: bool,
    pub compact_after_seconds: u64,
    pub show_metrics: Vec<String>,
    pub max_models: usize,
    pub share_by: String,
    pub provider: String,
    pub range: String,
    pub granularity: String,
    pub units: String,
    pub border: String,
    pub color: String,
}

pub const METRICS: [&str; 4] = ["today", "week", "month", "model_share"];

impl Default for Ui {
    fn default() -> Self {
        Self {
            theme: "dark".into(),
            start_view: "compact".into(),
            hover_expand: true,
            compact_after_seconds: 8,
            show_metrics: METRICS.map(str::to_owned).to_vec(),
            max_models: 5,
            share_by: "model".into(),
            provider: "all".into(),
            range: "7d".into(),
            granularity: "auto".into(),
            units: "auto".into(),
            border: "rounded".into(),
            color: "auto".into(),
        }
    }
}

impl Ui {
    pub const THEMES: &'static [&'static str] = &["dark", "light", "mono"];
    pub const VIEWS: &'static [&'static str] =
        &["compact", "summary", "trend", "models", "diagnostics"];
    pub const SHARES: &'static [&'static str] = &["model", "provider", "agent", "project"];
    pub const PROVIDERS: &'static [&'static str] = &["all", "codex", "claude_code"];
    pub const RANGES: &'static [&'static str] =
        &["24h", "7d", "30d", "12w", "12m", "today", "week", "month"];
    pub const GRAINS: &'static [&'static str] = &["auto", "hour", "day", "week", "month"];
    pub const UNITS: &'static [&'static str] = &["auto", "exact", "k", "m"];
    pub const BORDERS: &'static [&'static str] = &["rounded", "plain", "ascii"];
    pub const COLORS: &'static [&'static str] = &["auto", "truecolor", "256", "16", "mono"];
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
        ensure!(
            (2..=3600).contains(&self.general.refresh_interval_seconds),
            "更新間隔は2～3600秒で指定してください。"
        );
        ensure!(
            (1..=3600).contains(&ui.compact_after_seconds),
            "折り畳むまでの時間は1～3600秒で指定してください。"
        );
        ensure!(
            (1..=50).contains(&ui.max_models),
            "表示件数は1～50で指定してください。"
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
            "今日・今週・今月から1つ以上選び、項目の重複を除いてください。"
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
                "ui.{name} の指定を確認してください。"
            );
        }
        for src in [&self.collectors.codex, &self.collectors.claude_code] {
            ensure!(src.paths.len() <= 32, "収集元は各32か所までです。");
            for path in &src.paths {
                ensure!(
                    local_source(path)
                        && path.parent().is_some()
                        && !path.components().any(|c| matches!(c, Component::ParentDir))
                        && !path.is_file(),
                    "収集元にはローカルのフォルダーを絶対パスで指定してください。"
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
            "DB には配布フォルダー内の相対パスを指定してください。例 data/usage.sqlite3"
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
            "保存先にはローカルドライブのフォルダーを使ってください。"
        );
        Ok(Self(absolute))
    }
    pub fn detect(override_path: Option<PathBuf>) -> Result<Self> {
        match override_path {
            Some(p) => Self::at(p),
            None => Self::at(
                env::current_exe()?
                    .parent()
                    .context("実行フォルダーがありません。")?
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
                "指定した場所は保存先に使えません。"
            );
            current.push(part);
            match fs::symlink_metadata(&current) {
                Ok(m) => ensure!(!is_link(&m), "保存先にリンクやジャンクションを使えません。"),
                Err(e) if e.kind() == ErrorKind::NotFound => {}
                Err(_) => bail!("保存先を確認できません。書き込めるフォルダーに展開してください。"),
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
            Err(_) => bail!("config/config.toml を開けません。読み取り権限を確認してください。"),
        };
        ensure!(
            file.metadata()?.is_file(),
            "config/config.toml はファイルである必要があります。"
        );
        let mut raw = String::new();
        file.take(262145)
            .read_to_string(&mut raw)
            .context("設定は UTF-8 で保存してください。")?;
        ensure!(raw.len() <= 262144, "設定が256 KiBを超えています。");
        let cfg:Config=toml::from_str(raw.trim_start_matches('\u{feff}')).map_err(|e| {
            let line=e.span().map_or(1,|s|raw.as_bytes()[..s.start.min(raw.len())].iter().filter(|&&b|b==b'\n').count()+1);
            anyhow::anyhow!("config/config.toml の{line}行目付近で設定を読めません。項目名・値・タイムゾーンを確認してください。")
        })?;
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
            "設定が256 KiBを超えています。収集先の指定を減らしてください。"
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
            "別の操作で設定が変わりました。開き直してください。"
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
            .context("別の操作が進行中です。完了後に再実行してください。")?;
        Ok(file)
    }
}

pub const WRITABLE: &str =
    "保存できません。空き容量を確認し、書き込み可能なフォルダーに展開してください。";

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
