use super::*;

const CODEX: Provider = Provider::Codex;

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
pub(super) enum Counter {
    #[default]
    Unknown,
    Fresh,
    Known(Usage),
}

#[derive(Deserialize)]
#[serde(bound(deserialize = "'de: 'a"))]
struct Payload<'a> {
    #[serde(rename = "type")]
    kind: Field<'a>,
    id: Field<'a>,
    source: Field<'a>,
    thread_source: Field<'a>,
    cwd: Field<'a>,
    model: Field<'a>,
    parent_thread_id: Field<'a>,
    thread_id: Field<'a>,
    session_id: Field<'a>,
    turn_id: Field<'a>,
    response_id: Field<'a>,
    usage: Field<'a>,
    thread_token_usage: Field<'a>,
    info: Field<'a>,
}

#[derive(Deserialize)]
#[serde(bound(deserialize = "'de: 'a"))]
struct Info<'a> {
    last_token_usage: Field<'a>,
    total_token_usage: Field<'a>,
}

#[derive(Deserialize)]
#[serde(bound(deserialize = "'de: 'a"))]
struct Source<'a> {
    subagent: Field<'a>,
}

#[derive(Deserialize)]
#[serde(bound(deserialize = "'de: 'a"))]
struct Subagent<'a> {
    thread_spawn: Field<'a>,
}

fn usage_model(raw: Field<'_>, cursor: &Cursor, linked: bool) -> (Option<String>, bool) {
    if raw.is_none()
        && linked
        && let Some(name) = &cursor.model
        && name != "unknown"
    {
        return (Some(name.clone()), true);
    }
    (model(raw), false)
}

fn attribute(mut event: Event, from_turn: bool) -> Event {
    event.model_from_turn = from_turn;
    if from_turn && event.quality == Quality::Confirmed {
        event.quality = Quality::Derived;
    }
    event
}

pub(super) fn parse(
    line: Line<'_>,
    time_ms: Option<i64>,
    cursor: &mut Cursor,
    issues: &mut Issues,
) -> Option<Event> {
    let Some(p) = object::<Payload>(line.payload) else {
        issues.unsupported += 1;
        return None;
    };
    let turn = key(CODEX, "turn", p.turn_id);
    match line.kind.as_str() {
        "session_meta" => {
            let session = key(CODEX, "session", p.id.or(p.thread_id).or(p.session_id));
            let source = string(p.source);
            let sub = object::<Source>(p.source).and_then(|s| s.subagent);
            let spawn = object::<Subagent>(sub).and_then(|s| object::<Payload>(s.thread_spawn));
            let parent = key(
                CODEX,
                "session",
                p.parent_thread_id
                    .or(spawn.and_then(|s| s.parent_thread_id)),
            );
            let agent = if parent.is_some()
                || sub.is_some()
                || string(p.thread_source).as_deref() == Some("subagent")
            {
                Agent::Child
            } else if matches!(source.as_deref(), Some("cli" | "vscode" | "exec" | "mcp"))
                || string(p.thread_source).as_deref() == Some("user")
            {
                Agent::Root
            } else {
                Agent::Unknown
            };
            if session != cursor.session {
                *cursor = Cursor {
                    session,
                    legacy: if matches!(agent, Agent::Root) {
                        Counter::Fresh
                    } else {
                        Counter::Unknown
                    },
                    ..Cursor::default()
                };
            }
            cursor.project = key(CODEX, "project", p.cwd);
            cursor.parent = parent;
            cursor.agent = agent;
        }
        "turn_context" => {
            cursor.turn = turn;
            cursor.model = model(p.model);
            if let Some(project) = key(CODEX, "project", p.cwd) {
                cursor.project = Some(project);
            }
        }
        "token_usage_record" => {
            let usage = Usage::read(CODEX, p.usage, issues)?;
            let session = key(CODEX, "session", p.thread_id.or(p.session_id));
            let same_turn = session.is_some()
                && session == cursor.session
                && turn.is_some()
                && turn == cursor.turn;
            let (model, from_turn) = usage_model(p.model, cursor, same_turn);
            if cursor.session.is_none() {
                cursor.session.clone_from(&session);
            }
            let inherited;
            let context = if session.is_some() && cursor.session != session {
                inherited = Cursor {
                    session,
                    ..Cursor::default()
                };
                &inherited
            } else {
                &*cursor
            };
            let mut event = context.event(Kind::Record, time_ms, model, usage);
            if p.thread_token_usage.is_some() {
                let total = Usage::counter(p.thread_token_usage, issues);
                if let Some(v) = total.filter(|v| v.tokens.total() >= usage.tokens.total()) {
                    event.endpoint = Some(v.tokens.total());
                } else {
                    if total.is_some() {
                        issues.invalid_usage += 1;
                    }
                    event.quality = Quality::Partial;
                }
            }
            event.event_key = key(CODEX, "response", p.response_id).unwrap_or_else(|| {
                event.quality = Quality::Partial;
                fingerprint(&event, turn.as_deref())
            });
            return Some(attribute(event, from_turn));
        }
        "event_msg" => match string(p.kind).as_deref() {
            Some("token_count") => {
                let Some(info) = object::<Info>(p.info) else {
                    issues.missing_usage += 1;
                    return None;
                };
                let (model, from_turn) =
                    usage_model(p.model, cursor, turn.is_none() || turn == cursor.turn);
                return snapshot(cursor, info, time_ms, model, issues)
                    .map(|event| attribute(event, from_turn));
            }
            Some(
                "task_complete" | "turn_complete" | "turn_aborted" | "turn_started"
                | "task_started",
            ) => {
                cursor.turn = turn;
                cursor.model = None;
            }
            _ => {}
        },
        _ => {}
    }
    None
}

fn snapshot(
    cursor: &mut Cursor,
    info: Info<'_>,
    time_ms: Option<i64>,
    model: Option<String>,
    issues: &mut Issues,
) -> Option<Event> {
    let last = info
        .last_token_usage
        .and_then(|v| Usage::read(CODEX, Some(v), issues));
    let Some(raw) = info.total_token_usage else {
        if info.last_token_usage.is_none() {
            issues.missing_usage += 1;
        }
        let last = last?;
        let mut event = cursor.event(Kind::Increment, time_ms, model, last);
        event.quality = Quality::Partial;
        event.event_key = fingerprint(&event, cursor.turn.as_deref());
        if cursor.increment.as_ref() == Some(&event.event_key) {
            issues.replayed += 1;
            return None;
        }
        let prediction = match cursor.legacy {
            Counter::Known(usage) => usage.plus(last),
            Counter::Fresh | Counter::Unknown => Some(Usage {
                quality: Quality::Partial,
                ..last
            }),
        };
        let Some(prediction) = prediction else {
            issues.invalid_usage += 1;
            return None;
        };
        cursor.legacy = Counter::Known(prediction);
        cursor.increment = Some(event.event_key.clone());
        return Some(event);
    };
    let total = Usage::counter(Some(raw), issues)?;
    if total.tokens.total() == 0 {
        cursor.increment = None;
        if matches!(cursor.legacy, Counter::Known(_)) {
            cursor.epoch = cursor.epoch.saturating_add(1);
            issues.resets += 1;
        }
        cursor.legacy = Counter::Fresh;
        return None;
    }
    let endpoint = total.tokens.total();
    let mut partial = false;
    let available = match cursor.legacy {
        Counter::Known(prev) if prev.tokens.total() == endpoint => {
            issues.replayed += 1;
            if cursor.increment.take().is_some() {
                cursor.legacy = Counter::Known(total);
            }
            return None;
        }
        Counter::Known(prev) if prev.tokens.total() > endpoint => {
            if last.is_none_or(|u| u.tokens != total.tokens) {
                issues.invalid_usage += 1;
                return None;
            }
            issues.resets += 1;
            cursor.epoch = cursor.epoch.saturating_add(1);
            partial = true;
            total
        }
        Counter::Known(prev) => {
            let Some(delta) = difference(total, prev) else {
                issues.invalid_usage += 1;
                return None;
            };
            delta
        }
        Counter::Fresh | Counter::Unknown => {
            partial = matches!(cursor.legacy, Counter::Unknown) && last.is_none();
            Usage {
                quality: if total.quality == Quality::Partial {
                    Quality::Partial
                } else {
                    Quality::Derived
                },
                ..total
            }
        }
    };
    cursor.legacy = Counter::Known(total);
    cursor.increment = None;
    if info.last_token_usage.is_some() && last.is_none() {
        gap(issues, available.tokens.total());
        return None;
    }
    let mut usage = match last {
        Some(last) if last.tokens.total() < available.tokens.total() => {
            gap(issues, available.tokens.total() - last.tokens.total());
            partial = true;
            last
        }
        Some(last) if last.tokens == available.tokens => last,
        Some(last)
            if last.tokens.total() == available.tokens.total()
                && last.tokens.output == available.tokens.output
                && available.quality == Quality::Partial =>
        {
            last
        }
        Some(_) => {
            issues.invalid_usage += 1;
            partial = true;
            available
        }
        None => available,
    };
    if partial {
        usage.quality = Quality::Partial;
    }
    let mut event = cursor.event(Kind::Snapshot, time_ms, model, usage);
    event.endpoint = Some(endpoint);
    event.event_key = if cursor.session.is_none() {
        fingerprint(&event, cursor.turn.as_deref())
    } else {
        digest(&[
            CODEX.name(),
            "snapshot",
            &event.session_key,
            &cursor.epoch.to_string(),
            &endpoint.to_string(),
        ])
    };
    Some(event)
}

fn gap(issues: &mut Issues, size: i64) {
    issues.gaps += 1;
    issues.excluded_tokens = issues.excluded_tokens.saturating_add(size as u64);
}

fn difference(current: Usage, previous: Usage) -> Option<Usage> {
    let a = current.tokens;
    let b = previous.tokens;
    let output = a.output - b.output;
    let input = a.total() - b.total() - output;
    if input < 0 || output < 0 {
        return None;
    }
    let mut cache_read = a.cache_read - b.cache_read;
    let mut cache_write = a.cache_write - b.cache_write;
    let mut reasoning = a.reasoning - b.reasoning;
    let mut partial = current.quality == Quality::Partial || previous.quality == Quality::Partial;
    if cache_read < 0 || cache_write < 0 || cache_read + cache_write > input {
        cache_read = 0;
        cache_write = 0;
        partial = true;
    }
    if reasoning < 0 || reasoning > output {
        reasoning = 0;
        partial = true;
    }
    let tokens = Tokens {
        input_uncached: input - cache_read - cache_write,
        cache_read,
        cache_write,
        output,
        reasoning,
    };
    let original_total = current
        .original_total
        .zip(previous.original_total)
        .and_then(|(a, b)| (a >= b).then_some(a - b));
    let quality = if partial {
        Quality::Partial
    } else {
        Quality::Derived
    };
    Some(Usage {
        tokens,
        original_total,
        quality,
    })
}
