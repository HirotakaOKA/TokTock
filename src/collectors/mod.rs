use crate::clock::{floor_ms, timestamp};
use serde::{Deserialize, Serialize};
use serde_json::value::RawValue;

use crate::domain::{Event, Issues, Kind, Provider, Quality, Tokens, digest, valid_model};

mod codex;
mod usage;

use usage::Usage;

#[derive(Default, Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Cursor {
    session: Option<String>,
    parent: Option<String>,
    project: Option<String>,
    agent: Agent,
    model: Option<String>,
    turn: Option<String>,
    legacy: codex::Counter,
    increment: Option<String>,
    epoch: i64,
}

#[derive(Default, Debug, Clone, Copy, Serialize, Deserialize)]
enum Agent {
    Root,
    Child,
    #[default]
    Unknown,
}

type Field<'a> = Option<&'a RawValue>;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", bound(deserialize = "'de: 'a"))]
struct Line<'a> {
    #[serde(rename = "type")]
    kind: String,
    timestamp: Field<'a>,
    payload: Field<'a>,
    message: Field<'a>,
    session_id: Field<'a>,
    parent_session_id: Field<'a>,
    agent_id: Field<'a>,
    is_sidechain: Field<'a>,
    request_id: Field<'a>,
    cwd: Field<'a>,
}

#[derive(Deserialize)]
#[serde(bound(deserialize = "'de: 'a"))]
struct Assistant<'a> {
    id: Field<'a>,
    model: Field<'a>,
    role: Field<'a>,
    stop_reason: Field<'a>,
    usage: Field<'a>,
}

fn object<'a, T: Deserialize<'a>>(field: Field<'a>) -> Option<T> {
    let field = field?.get();
    if !field.starts_with('{') {
        return None;
    }
    serde_json::from_str(field).ok()
}

fn string(field: Field<'_>) -> Option<String> {
    serde_json::from_str::<String>(field?.get())
        .ok()
        .filter(|s| !s.trim().is_empty())
}

fn key(provider: Provider, category: &str, field: Field<'_>) -> Option<String> {
    Some(digest(&[provider.name(), category, &string(field)?]))
}

fn model(field: Field<'_>) -> Option<String> {
    string(field).filter(|v| valid_model(v))
}

pub fn parse(
    provider: Provider,
    bytes: &[u8],
    cursor: &mut Cursor,
    issues: &mut Issues,
) -> Option<Event> {
    let Ok(json) = std::str::from_utf8(bytes) else {
        issues.invalid_json += 1;
        return None;
    };
    let line = match serde_json::from_str::<Line>(json) {
        Ok(line) if json.trim_start().starts_with('{') => line,
        Ok(_) => {
            issues.unsupported += 1;
            return None;
        }
        Err(e) => {
            if e.is_data() {
                issues.unsupported += 1;
            } else {
                issues.invalid_json += 1;
            }
            return None;
        }
    };
    let time_ms = string(line.timestamp)
        .and_then(|s| timestamp(&s).ok())
        .map(floor_ms);
    match (provider, line.kind.as_str()) {
        (Provider::Codex, "session_meta" | "turn_context" | "token_usage_record" | "event_msg") => {
            codex::parse(line, time_ms, cursor, issues)
        }
        (Provider::ClaudeCode, "assistant") => assistant(line, time_ms, issues),
        (
            Provider::Codex,
            "response_item"
            | "compacted"
            | "world_state"
            | "security_risk_score"
            | "dynamic_tools_updated"
            | "inter_agent_communication"
            | "inter_agent_communication_metadata"
            | "retained_context"
            | "realtime_item",
        )
        | (
            Provider::ClaudeCode,
            "user"
            | "summary"
            | "progress"
            | "system"
            | "result"
            | "attachment"
            | "file-history-snapshot"
            | "queue-operation"
            | "api-request-route"
            | "api-request-blob"
            | "api-request-shape"
            | "api-request"
            | "atis-latch"
            | "cost-state"
            | "last-prompt"
            | "custom-title"
            | "agent-name"
            | "ai-title"
            | "pr-link"
            | "mode"
            | "permission-mode"
            | "worktree-state"
            | "tag",
        ) => None,
        _ => {
            issues.unsupported += 1;
            None
        }
    }
}

fn assistant(line: Line<'_>, time_ms: Option<i64>, issues: &mut Issues) -> Option<Event> {
    let Some(msg) = object::<Assistant>(line.message) else {
        issues.unsupported += 1;
        return None;
    };
    if string(msg.role).is_some_and(|role| role != "assistant") {
        issues.unsupported += 1;
        return None;
    }
    let provider = Provider::ClaudeCode;
    let usage = Usage::read(provider, msg.usage, issues)?;
    let session = key(provider, "session", line.session_id);
    let parent = key(provider, "session", line.parent_session_id);
    let agent = match line
        .is_sidechain
        .and_then(|v| serde_json::from_str::<bool>(v.get()).ok())
    {
        _ if parent.is_some() || string(line.agent_id).is_some() => Agent::Child,
        Some(true) => Agent::Child,
        Some(false) => Agent::Root,
        None => Agent::Unknown,
    };
    let id = key(provider, "response", msg.id);
    let context = Cursor {
        session,
        parent,
        project: key(provider, "project", line.cwd),
        agent,
        ..Cursor::default()
    };
    let mut event = context.event(Kind::Assistant, time_ms, model(msg.model), usage);
    event.finalized = string(msg.stop_reason).is_some();
    if id.is_none() {
        event.quality = Quality::Partial;
    }
    event.request_key = key(provider, "request", line.request_id);
    event.event_key = id
        .or_else(|| event.request_key.clone())
        .unwrap_or_else(|| fingerprint(&event, None));
    Some(event)
}

impl Cursor {
    fn event(
        &self,
        kind: Kind,
        time_ms: Option<i64>,
        model: Option<String>,
        usage: Usage,
    ) -> Event {
        let provider = if kind == Kind::Assistant {
            Provider::ClaudeCode
        } else {
            Provider::Codex
        };
        let quality = if self.session.is_none()
            || model.as_deref().is_none_or(|s| s == "unknown")
            || time_ms.is_none()
        {
            Quality::Partial
        } else {
            usage.quality
        };
        Event {
            provider,
            session_key: self
                .session
                .clone()
                .unwrap_or_else(|| provider.unknown_session()),
            event_key: String::new(),
            request_key: None,
            parent_key: self.parent.clone(),
            project_key: self.project.clone(),
            agent: match self.agent {
                Agent::Root => "root",
                Agent::Child => "child",
                Agent::Unknown => "unknown",
            }
            .to_owned(),
            time_ms,
            model: model.unwrap_or_else(|| "unknown".to_owned()),
            model_from_turn: false,
            tokens: usage.tokens,
            original_total: usage.original_total,
            quality,
            kind,
            finalized: true,
            epoch: self.epoch,
            endpoint: None,
        }
    }
}

fn fingerprint(event: &Event, turn: Option<&str>) -> String {
    let t = event.tokens;
    digest(&[
        event.provider.name(),
        event.kind.name(),
        &event.session_key,
        turn.unwrap_or(""),
        &event.epoch.to_string(),
        &event.time_ms.map(|ms| ms.to_string()).unwrap_or_default(),
        &event.model,
        &t.input_uncached.to_string(),
        &t.cache_read.to_string(),
        &t.cache_write.to_string(),
        &t.output.to_string(),
        &t.reasoning.to_string(),
    ])
}
