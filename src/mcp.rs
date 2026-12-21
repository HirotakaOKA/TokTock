use crate::clock::Zone;
use crate::{
    aggregate::{self, Filter, Granularity, Group, Period, Window},
    config::{Config, Home},
    db,
    domain::{Provider, valid_model},
    quota, report, scan,
};
use jiff::{SignedDuration as Duration, Timestamp};
use rmcp::{
    ErrorData, RoleServer, ServerHandler, ServiceExt,
    model::{
        CallToolRequestParams, CallToolResponse, CallToolResult, CustomRequest, CustomResult,
        ErrorCode, Implementation, JsonObject, ListToolsResult, PaginatedRequestParams,
        ServerCapabilities, ServerConfig, Tool, ToolAnnotations,
    },
    service::{QuitReason, RequestContext},
    transport::{async_rw::AsyncRwTransport, stdio_pipes},
};
use serde_json::{Value, json};

const MAX_RESULT_BYTES: usize = 512 * 1024;
const INVALID: &str = "Check the argument names, types and values.";
const RANGE: &str = "Use RFC 3339 timestamps with UTC offsets for from and to. The start must precede the end by at most 3660 days.";
const READ: &str = "Cannot read usage. Run toktock doctor to check log collection.";
type Answer<T> = Result<T, &'static str>;

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Summary,
    Series,
    Models,
    Session,
    Status,
    Quota,
    AccountUsage,
}

const TOOLS: [(&str, Kind, &str); 7] = [
    (
        "get_usage_summary",
        Kind::Summary,
        "Get token totals and usage shares by model and provider. Weeks start on Monday.",
    ),
    (
        "get_usage_timeseries",
        Kind::Series,
        "Get up to 1500 time buckets. A bucket with no events is not proof of missing data.",
    ),
    (
        "get_usage_by_model",
        Kind::Models,
        "Get top models plus Other. unknown_ratio is the fraction of tokens with no model.",
    ),
    (
        "get_session_usage",
        Kind::Session,
        "Get session totals including undated events. Use the anonymous key from toktock sessions.",
    ),
    (
        "get_collection_status",
        Kind::Status,
        "Get the last scan, data quality and collection statistics. Does not start a scan.",
    ),
    (
        "get_codex_quota_status",
        Kind::Quota,
        "Read saved Codex 7-day and 5-hour limits. When enabled, Codex CLI may verify the workspace online. This tool never refreshes limits or controls tasks.",
    ),
    (
        "get_codex_account_usage",
        Kind::AccountUsage,
        "Read saved Codex account token usage reported by App Server. Coverage of CLI, Cloud and ChatGPT chats is unverified. When enabled, Codex CLI may verify the workspace online. This tool never refreshes usage.",
    ),
];

fn schema(kind: Kind) -> JsonObject {
    let mut fields = JsonObject::new();
    let mut schema = JsonObject::from_iter([
        ("type".into(), json!("object")),
        ("additionalProperties".into(), json!(false)),
    ]);
    if !matches!(kind, Kind::Status | Kind::Quota | Kind::AccountUsage) {
        fields.insert(
            "provider".into(),
            json!({"type":"string","enum":["codex","claude_code"]}),
        );
    }
    if kind == Kind::Session {
        fields.insert(
            "session_key".into(),
            json!({"type":"string","pattern":"^[0-9a-f]{32}$"}),
        );
        schema.insert("required".into(), json!(["session_key"]));
    }
    if matches!(kind, Kind::Summary | Kind::Models | Kind::Series) {
        fields.insert(
            "timezone".into(),
            json!({"type":"string","description":"IANA zone, defaults to the TokTock setting."}),
        );
        fields.insert(
            "model".into(),
            json!({
                "type":"string","minLength":1,"maxLength":96,"pattern":"^[A-Za-z0-9._+:-]+$",
                "description":"Exact model name. Unavailable when models are hidden."
            }),
        );
        fields.insert("from".into(), json!({"type":"string","format":"date-time","description":"Inclusive start with UTC offset."}));
        fields.insert("to".into(), json!({"type":"string","format":"date-time","description":"Exclusive end with UTC offset, up to 3660 days after the start."}));
        if kind == Kind::Series {
            fields.insert(
                "granularity".into(),
                json!({"type":"string","enum":["hour","day","week","month"]}),
            );
            schema.insert("required".into(), json!(["from", "to", "granularity"]));
        } else {
            fields.insert(
                "period".into(),
                json!({
                    "type":"string","enum":["today","week","month","custom"],"default":"today",
                    "description":"Only custom accepts and requires from and to."
                }),
            );
            schema.insert(
                "if".into(),
                json!({"required":["period"],"properties":{"period":{"const":"custom"}}}),
            );
            schema.insert("then".into(), json!({"required":["from","to"]}));
            schema.insert(
                "else".into(),
                json!({"properties":{"from":false,"to":false}}),
            );
        }
        if kind == Kind::Models {
            fields.insert(
                "limit".into(),
                json!({"type":"integer","minimum":1,"maximum":100,"default":10}),
            );
        }
    }
    schema.insert("properties".into(), Value::Object(fields));
    schema
}

struct Server(Home, quota::Verifier);

impl Server {
    async fn codex(&self, kind: Kind, args: JsonObject) -> Answer<Value> {
        if !args.is_empty() {
            return Err(INVALID);
        }
        let cfg = self.0.read().map_err(|_| "Check the TokTock settings.")?;
        let account = kind == Kind::AccountUsage;
        let enabled = if account {
            cfg.quota.account_usage
        } else {
            cfg.quota.enabled
        };
        let view = if enabled {
            self.1.read(&self.0).await
        } else {
            quota::query(&self.0, Default::default(), false)
        };
        if account {
            return Ok(view.account.json(cfg.quota, Timestamp::now()));
        }
        let mut data = view.json(cfg.quota, Timestamp::now());
        data["timezone"] = json!(cfg.general.timezone);
        for key in [
            "period_start_utc",
            "period_end_utc",
            "data_quality",
            "last_scan_utc",
        ] {
            data[key] = Value::Null;
        }
        Ok(data)
    }
}

impl ServerHandler for Server {
    fn get_info(&self) -> ServerConfig {
        ServerConfig::new(ServerCapabilities::builder().enable_tools().build())
            .with_server_info(Implementation::new("TokTock", env!("CARGO_PKG_VERSION")))
    }

    async fn list_tools(
        &self,
        _: Option<PaginatedRequestParams>,
        _: RequestContext<RoleServer>,
    ) -> Result<ListToolsResult, ErrorData> {
        let tools = TOOLS
            .into_iter()
            .map(|(name, kind, description)| {
                Tool::new(name, description, schema(kind)).with_annotations(
                    ToolAnnotations::new()
                        .read_only(true)
                        .open_world(false)
                        .destructive(false)
                        .idempotent(true),
                )
            })
            .collect();
        Ok(ListToolsResult::with_all_items(tools))
    }

    async fn on_custom_request(
        &self,
        _: CustomRequest,
        _: RequestContext<RoleServer>,
    ) -> Result<CustomResult, ErrorData> {
        Err(ErrorData::new(
            ErrorCode::METHOD_NOT_FOUND,
            "Unknown method",
            None,
        ))
    }

    async fn call_tool(
        &self,
        request: CallToolRequestParams,
        _: RequestContext<RoleServer>,
    ) -> Result<CallToolResponse, ErrorData> {
        let (_, kind, _) = TOOLS
            .into_iter()
            .find(|(name, _, _)| *name == request.name)
            .ok_or_else(|| ErrorData::invalid_params("Unknown tool", None))?;
        let now = Timestamp::now();
        let error = |message: &'static str| {
            CallToolResult::structured_error(json!({
                "message": message, "as_of_utc": now, "timezone": null, "period_start_utc": null,
                "period_end_utc": null, "data_quality": null, "last_scan_utc": null, "stale": true
            }))
        };
        let args = request.arguments.unwrap_or_default();
        let response = if matches!(kind, Kind::Quota | Kind::AccountUsage) {
            self.codex(kind, args).await
        } else {
            execute(&self.0, kind, args, now)
        };
        let result = match response {
            Ok(value) => CallToolResult::structured(value),
            Err(message) => error(message),
        };
        if !serde_json::to_vec(&result).is_ok_and(|b| b.len() <= MAX_RESULT_BYTES) {
            return Ok(
                error("Response too large. Choose a shorter period or a lower limit.").into(),
            );
        }
        Ok(result.into())
    }
}

pub fn serve(home: Home) -> anyhow::Result<()> {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?;
    runtime.block_on(async {
        let (input, output) = stdio_pipes();
        let transport = AsyncRwTransport::new_server(input, output).with_max_line_length(64 * 1024);
        let service = Server(home, quota::Verifier::default())
            .serve(transport)
            .await
            .map_err(|_| anyhow::anyhow!("Cannot start the MCP connection."))?;
        match service.waiting().await {
            Ok(QuitReason::Closed | QuitReason::Cancelled) => Ok(()),
            _ => anyhow::bail!("The MCP connection was interrupted."),
        }
    })
}

enum Query {
    Summary(Window, Filter),
    Series(Window, Filter, Granularity),
    Models(Window, Filter, usize),
    Session(String, Option<Provider>),
    Status,
}

fn text(args: &mut JsonObject, key: &str) -> Answer<Option<String>> {
    match args.remove(key) {
        None => Ok(None),
        Some(Value::String(s)) => Ok(Some(s)),
        _ => Err(INVALID),
    }
}

fn provider(value: &str) -> Answer<Provider> {
    match value {
        "codex" => Ok(Provider::Codex),
        "claude_code" => Ok(Provider::ClaudeCode),
        _ => Err(INVALID),
    }
}

fn valid_key(key: &str) -> bool {
    key.len() == 32 && key.bytes().all(|c| matches!(c, b'0'..=b'9' | b'a'..=b'f'))
}

fn custom(args: &mut JsonObject) -> Answer<Window> {
    let mut timestamp = |key| {
        let value = text(args, key)?.ok_or(RANGE)?;
        if !matches!(value.as_bytes().get(10), Some(b'T' | b't')) {
            return Err(RANGE);
        }
        crate::clock::timestamp(&value).map_err(|_| RANGE)
    };
    Window::new(timestamp("from")?, timestamp("to")?).map_err(|_| RANGE)
}

fn parse(kind: Kind, mut args: JsonObject, cfg: &Config, now: Timestamp) -> Answer<(Query, Zone)> {
    let mut tz = cfg.general.timezone.clone();
    let source = if kind == Kind::Status {
        None
    } else {
        text(&mut args, "provider")?
            .as_deref()
            .map(provider)
            .transpose()?
    };
    let query = match kind {
        Kind::Quota | Kind::AccountUsage => return Err(INVALID),
        Kind::Status => Query::Status,
        Kind::Session => {
            let key = text(&mut args, "session_key")?.ok_or(INVALID)?;
            if !valid_key(&key) {
                return Err(INVALID);
            }
            Query::Session(key, source)
        }
        Kind::Summary | Kind::Models | Kind::Series => {
            if let Some(zone) = text(&mut args, "timezone")? {
                tz = zone.parse().map_err(|_| INVALID)?;
            }
            let model = text(&mut args, "model")?;
            if cfg.mcp.hide_models && model.is_some() {
                return Err("Cannot filter by model while model names are hidden.");
            }
            if model.as_ref().is_some_and(|m| !valid_model(m)) {
                return Err(INVALID);
            }
            let filter = Filter {
                provider: source,
                model,
                session_key: None,
            };
            if kind == Kind::Series {
                let granularity = match text(&mut args, "granularity")?.as_deref() {
                    Some("hour") => Granularity::Hour,
                    Some("day") => Granularity::Day,
                    Some("week") => Granularity::Week,
                    Some("month") => Granularity::Month,
                    _ => return Err(INVALID),
                };
                Query::Series(custom(&mut args)?, filter, granularity)
            } else {
                let calendar = |p| Window::calendar(now, &tz, p).map_err(|_| RANGE);
                let window = match text(&mut args, "period")?.as_deref() {
                    None | Some("today") => calendar(Period::Today)?,
                    Some("week") => calendar(Period::Week)?,
                    Some("month") => calendar(Period::Month)?,
                    Some("custom") => custom(&mut args)?,
                    _ => return Err(INVALID),
                };
                if kind == Kind::Models {
                    let limit = match args.remove("limit") {
                        None => 10,
                        Some(value) => value
                            .as_u64()
                            .filter(|n| (1..=100).contains(n))
                            .ok_or(INVALID)? as usize,
                    };
                    Query::Models(window, filter, limit)
                } else {
                    Query::Summary(window, filter)
                }
            }
        }
    };
    if !args.is_empty() {
        return Err(INVALID);
    }
    Ok((query, tz))
}

fn execute(home: &Home, kind: Kind, args: JsonObject, now: Timestamp) -> Answer<Value> {
    let cfg = home.read().map_err(|_| "Check the TokTock settings.")?;
    let (query, tz) = parse(kind, args, &cfg, now)?;
    let path = home.database(&cfg).map_err(|_| READ)?;
    let mut reader =
        db::reader(&path).map_err(|_| "Cannot open the database. Run toktock scan first.")?;
    let tx = reader.transaction().map_err(|_| READ)?;
    let status = scan::status(&tx).map_err(|_| READ)?;
    let mut result = json!({
        "as_of_utc": now, "timezone": tz, "period_start_utc": null, "period_end_utc": null,
        "data_quality": {
            "undated_events": status.undated_events, "undated_tokens": status.undated_tokens,
            "collection_warnings": status.warnings(), "collection_gaps": status.issues.gaps,
            "pending_files": status.pending_files, "retained_files": status.stats.retained_files,
            "excluded_tokens": status.issues.excluded_tokens, "unallocated_tokens": status.unallocated_tokens,
            "ambiguous_records": status.ambiguous_records, "unknown_model_events": status.unknown_model_events,
            "turn_model_events": status.turn_model_events,
            "unknown_session_events": status.unknown_session_events
        },
        "last_scan_utc": status.last_scan_utc,
        "stale": status.stale(now, cfg.general.refresh_interval_seconds)
    });
    match query {
        Query::Status => result["collection"] = json!(status),
        Query::Session(key, source) => {
            let session = report::sessions(&tx, Some(&key), source, 1)
                .map_err(|_| READ)?
                .into_iter()
                .next()
                .ok_or("No matching session found.")?;
            if provider(&session.provider).is_err()
                || !matches!(session.agent.as_str(), "root" | "child" | "unknown")
                || session.parent_key.as_deref().is_some_and(|v| !valid_key(v))
            {
                return Err(READ);
            }
            result["period_start_utc"] = json!(session.first_event_utc);
            result["period_end_utc"] = json!(
                session
                    .last_event_utc
                    .and_then(|t| t.checked_add(Duration::from_millis(1)).ok())
            );
            result["session"] = json!(session);
        }
        Query::Series(window, filter, granularity) => {
            let buckets = aggregate::timeseries(&tx, window, &tz, &filter, granularity).map_err(
                |_| "Cannot load the time series. Use at most 1500 buckets and check log collection.",
            )?;
            result["period_start_utc"] = json!(window.start);
            result["period_end_utc"] = json!(window.end);
            result["granularity"] = json!(granularity);
            result["data_gaps"] = json!({
                "empty_buckets":buckets.iter().filter(|b| b.events == 0).count(),
                "collection_gaps":status.issues.gaps
            });
            result["buckets"] = json!(buckets);
        }
        Query::Summary(window, ref filter) | Query::Models(window, ref filter, _) => {
            result["period_start_utc"] = json!(window.start);
            result["period_end_utc"] = json!(window.end);
            let totals = aggregate::totals(&tx, window, filter).map_err(|_| READ)?;
            result["totals"] = json!(totals);
            let limit = if let Query::Models(_, _, limit) = query {
                let unknown = match filter.model.as_deref() {
                    None if totals.unknown_model_events > 0 => {
                        let filter = Filter {
                            model: Some("unknown".into()),
                            ..filter.clone()
                        };
                        aggregate::totals(&tx, window, &filter)
                            .map_err(|_| READ)?
                            .total
                    }
                    Some("unknown") => totals.total,
                    _ => 0,
                };
                result["unknown_ratio"] = json!(if totals.total > 0 {
                    unknown as f64 / totals.total as f64
                } else {
                    0.0
                });
                limit
            } else {
                let rows = aggregate::breakdown(&tx, window, filter, Group::Provider, 2)
                    .map_err(|_| READ)?;
                if rows.iter().any(|row| provider(&row.name).is_err()) {
                    return Err(READ);
                }
                result["by_provider"] = json!(rows);
                cfg.ui.max_models
            };
            result["by_model"] = if cfg.mcp.hide_models {
                json!([])
            } else {
                let rows = aggregate::breakdown(&tx, window, filter, Group::Model, limit)
                    .map_err(|_| READ)?;
                if rows.iter().any(|row| !valid_model(&row.name)) {
                    return Err(READ);
                }
                json!(rows)
            };
        }
    }
    Ok(result)
}
