use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize, clap::ValueEnum)]
#[serde(rename_all = "snake_case")]
#[value(rename_all = "snake_case")]
pub enum Provider {
    Codex,
    #[value(alias = "claude", alias = "claude-code")]
    ClaudeCode,
}

impl Provider {
    pub fn unknown_session(self) -> String {
        digest(&[self.name(), "unknown"])
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Codex => "codex",
            Self::ClaudeCode => "claude_code",
        }
    }
}

pub fn digest(parts: &[&str]) -> String {
    let mut h = blake3::Hasher::new();
    for p in parts {
        h.update(&(p.len() as u64).to_le_bytes());
        h.update(p.as_bytes());
    }
    h.finalize().to_hex()[..32].to_owned()
}

pub fn valid_model(model: &str) -> bool {
    !model.is_empty()
        && model.len() <= 96
        && model
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"._-+:".contains(&c))
        && ![
            "sk-",
            "ghp_",
            "github_pat_",
            "gho_",
            "ghs_",
            "ghr_",
            "ghu_",
            "AKIA",
        ]
        .iter()
        .any(|v| model.starts_with(v))
}

#[derive(Default, Debug, Clone, Copy, Serialize, Deserialize, Eq, PartialEq)]
pub struct Tokens {
    pub input_uncached: i64,
    pub cache_read: i64,
    pub cache_write: i64,
    pub output: i64,
    pub reasoning: i64,
}

impl Tokens {
    pub fn total(&self) -> i64 {
        self.input_uncached + self.cache_read + self.cache_write + self.output
    }
}

#[derive(Debug, Clone, Copy, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Quality {
    Confirmed,
    Derived,
    Partial,
    Unknown,
}

impl Quality {
    pub fn name(self) -> &'static str {
        match self {
            Self::Confirmed => "confirmed",
            Self::Derived => "derived",
            Self::Partial => "partial",
            Self::Unknown => "unknown",
        }
    }
}

#[derive(Debug, Clone, Copy, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    Record,
    Snapshot,
    Increment,
    Assistant,
}

impl Kind {
    pub fn name(self) -> &'static str {
        match self {
            Self::Record => "record",
            Self::Snapshot => "snapshot",
            Self::Increment => "increment",
            Self::Assistant => "assistant",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Eq, PartialEq)]
pub struct Event {
    pub provider: Provider,
    pub session_key: String,
    pub event_key: String,
    pub request_key: Option<String>,
    pub parent_key: Option<String>,
    pub project_key: Option<String>,
    pub agent: String,
    pub time_ms: Option<i64>,
    pub model: String,
    pub model_from_turn: bool,
    pub tokens: Tokens,
    pub original_total: Option<i64>,
    pub quality: Quality,
    pub kind: Kind,
    pub finalized: bool,
    pub epoch: i64,
    pub endpoint: Option<i64>,
}

#[derive(Debug, Default, Clone, Copy, Serialize, Deserialize, Eq, PartialEq)]
#[serde(default)]
pub struct Issues {
    pub invalid_json: u64,
    pub unsupported: u64,
    pub missing_usage: u64,
    pub invalid_usage: u64,
    pub oversized: u64,
    pub replayed: u64,
    pub resets: u64,
    pub gaps: u64,
    pub excluded_tokens: u64,
}
