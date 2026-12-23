//! Keep only the fields needed by the monitor. No server strings become diagnostics.
use super::{Issue, Result, View, Window};
use jiff::Timestamp;
use serde::Serialize;
use serde_json::Value;

fn optional_str(v: &Value) -> Result<Option<&str>> {
    if v.is_null() {
        Ok(None)
    } else {
        v.as_str().map(Some).ok_or(Issue::Protocol)
    }
}

fn official_config(v: &Value) -> bool {
    let official = |key: &str, choices: &[&str]| {
        v[key].is_null()
            || v[key]
                .as_str()
                .is_some_and(|s| choices.contains(&s.trim_end_matches('/')))
    };
    v.is_object()
        && (v["model_provider"].is_null() || v["model_provider"] == "openai")
        && v["gateway"].is_null()
        && v["model_providers"]["openai"].is_null()
        && official(
            "chatgpt_base_url",
            &[
                "https://chatgpt.com/backend-api",
                "https://chatgpt.com",
                "https://gov.chatgpt.com/backend-api",
            ],
        )
        && official("openai_base_url", &["https://api.openai.com/v1"])
}

pub(super) fn provider(r: &Value) -> Result<()> {
    let cfg = &r["config"];
    if !cfg.is_object() || cfg.get("model_provider").is_none() {
        return Err(Issue::Protocol);
    }
    if !official_config(cfg)
        || optional_str(&cfg["profile"])?
            .is_some_and(|name| !official_config(&cfg["profiles"][name]))
    {
        return Err(Issue::Provider);
    }
    Ok(())
}

fn identity(s: &Value) -> Result<&str> {
    s.as_str()
        .filter(|s| {
            !s.is_empty() && s.len() <= 256 && s.bytes().all(|b| b.is_ascii_graphic() && b != b'@')
        })
        .ok_or(Issue::Identity)
}

fn owner_key(workspace: &blake3::Hash, user: &str) -> String {
    let mut key = blake3::Hasher::new_derive_key("TokTock Codex OpenAI managed workspace v1");
    key.update(workspace.as_bytes());
    key.update(user.as_bytes());
    key.finalize().to_hex().to_string()
}

#[derive(Clone, PartialEq, Eq)]
pub(super) struct Owner {
    pub key: String,
    workspace: blake3::Hash,
    origin: Option<String>,
}

impl Owner {
    fn new(user: &Value, workspace: &Value) -> Result<Self> {
        let user = identity(user)?;
        let workspace = blake3::hash(identity(workspace)?.as_bytes());
        Ok(Self {
            key: owner_key(&workspace, user),
            workspace,
            origin: None,
        })
    }

    // This local read works even when the account backend cannot be reached.
    pub fn managed(list: &Value) -> Result<Self> {
        let sessions = list["sessions"].as_array().ok_or(Issue::Protocol)?;
        if sessions.is_empty() && list["activeSessionId"].is_null() {
            return Err(Issue::SignedOut);
        }
        let id = identity(&list["activeSessionId"])?;
        let mut active = sessions.iter().filter(|s| s["isActive"] == true);
        let s = active.next().ok_or(Issue::Identity)?;
        if active.next().is_some() || s["sessionId"] != id {
            return Err(Issue::Identity);
        }
        Self::new(&s["userId"], &s["selectedWorkspaceAccountId"])
    }

    pub fn account(r: &Value) -> Result<Self> {
        if r["account"].is_null() {
            return Err(Issue::SignedOut);
        }
        if r["account"]["type"] != "chatgpt" || r["requiresOpenaiAuth"] != true {
            return Err(Issue::Provider);
        }
        let routing = &r["workspaceRouting"];
        if !matches!(
            routing["backendOrigin"].as_str(),
            Some("https://chatgpt.com" | "https://gov.chatgpt.com")
        ) {
            return Err(Issue::Identity);
        }
        let mut owner = Self::new(&r["userId"], &routing["chatgptAccountId"])?;
        owner.origin = routing["backendOrigin"].as_str().map(str::to_owned);
        Ok(owner)
    }

    pub fn matches_session(&self, session: &Self) -> bool {
        self.key == session.key && self.workspace == session.workspace
    }
}

pub(super) fn reason(raw: &str) -> &'static str {
    match raw {
        "rate_limit_reached" => "rate_limit_reached",
        "workspace_owner_credits_depleted" => "workspace_owner_credits_depleted",
        "workspace_member_credits_depleted" => "workspace_member_credits_depleted",
        "workspace_owner_usage_limit_reached" => "workspace_owner_usage_limit_reached",
        "workspace_member_usage_limit_reached" => "workspace_member_usage_limit_reached",
        _ => "unknown",
    }
}

#[derive(Serialize)]
pub(super) struct Bucket {
    pub id: String,
    pub windows: [Option<Window>; 2],
    pub reached: Option<&'static str>,
}

impl Bucket {
    fn parse(key: &str, v: &Value) -> Result<Self> {
        if !v.is_object()
            || optional_str(&v["limitId"])?.is_some_and(|id| id != key)
            // Use the same short identifier and credential-prefix policy as model names.
            || !crate::domain::valid_model(key)
        {
            return Err(Issue::Protocol);
        }
        let window = |name: &str| -> Result<Option<Window>> {
            let field = &v[name];
            if field.is_null() {
                return Ok(None);
            }
            if !field.is_object() {
                return Err(Issue::Protocol);
            }
            let w: Window = serde_json::from_value(field.clone()).map_err(|_| Issue::Protocol)?;
            if w.used_percent.is_some_and(|p| p > 100)
                || w.resets_at
                    .is_some_and(|s| Timestamp::from_second(s).is_err())
            {
                return Err(Issue::Protocol);
            }
            Ok(Some(w))
        };
        Ok(Self {
            id: key.to_owned(),
            windows: [window("primary")?, window("secondary")?],
            reached: optional_str(&v["rateLimitReachedType"])?.map(reason),
        })
    }
}

#[derive(Serialize)]
pub(super) struct Snapshot {
    pub buckets: Vec<Bucket>,
    pub allowed: Option<bool>,
}

impl Snapshot {
    pub fn read(owner: &Owner, r: &Value) -> Result<Self> {
        if (!r["accountId"].is_null()
            && blake3::hash(identity(&r["accountId"])?.as_bytes()) != owner.workspace)
            || (!r["userId"].is_null()
                && owner_key(&owner.workspace, identity(&r["userId"])?) != owner.key)
        {
            return Err(Issue::Changed);
        }
        let allowed = match &r["ordinaryUsageAllowed"] {
            Value::Null => None,
            Value::Bool(v) => Some(*v),
            _ => return Err(Issue::Protocol),
        };
        let mut buckets = vec![];
        if !r["rateLimitsByLimitId"].is_null() {
            let map = r["rateLimitsByLimitId"]
                .as_object()
                .ok_or(Issue::Protocol)?;
            if map.len() > 128 {
                return Err(Issue::Protocol);
            }
            for (id, bucket) in map {
                if !bucket.is_null() {
                    buckets.push(Bucket::parse(id, bucket)?);
                }
            }
            if !map.contains_key("codex") && r["rateLimits"]["limitId"] == "codex" {
                buckets.push(Bucket::parse("codex", &r["rateLimits"])?);
            }
            buckets.sort_by(|a, b| a.id.cmp(&b.id));
        } else if !r["rateLimits"].is_null() {
            let v = &r["rateLimits"];
            buckets.push(Bucket::parse(
                optional_str(&v["limitId"])?.unwrap_or("codex"),
                v,
            )?);
        } else if r.get("rateLimits").is_none() && r.get("rateLimitsByLimitId").is_none() {
            return Err(Issue::Protocol);
        }
        Ok(Self { buckets, allowed })
    }

    pub fn view(&self, captured: i64) -> View {
        let mut out = View {
            captured_at: Some(captured),
            ..View::default()
        };
        if let Some(bucket) = self.buckets.iter().find(|b| b.id == "codex") {
            let single = |kind: &str| {
                let mut found = bucket.windows.iter().flatten().filter(|w| w.kind() == kind);
                let first = found.next().copied();
                first.filter(|_| found.next().is_none())
            };
            out.weekly = single("weekly");
            out.short_term = single("short_term");
            out.ordinary_allowed = self.allowed;
            out.reached = bucket.reached;
        }
        if out.weekly.and_then(|w| w.used_percent).is_none()
            && out.short_term.and_then(|w| w.used_percent).is_none()
        {
            out.issue = Some(Issue::Unavailable);
        }
        out
    }
}
