# Query TokTock through MCP

TokTock 0.2.1 runs a read-only Model Context Protocol (MCP) server over standard input and output. It reads the last scan from local SQLite. You can close the dashboard and keep querying the data. To refresh it, run `.\toktock.exe scan` separately or leave the dashboard open.

## Decide what to share

Register TokTock only with clients you trust. A client can send results to an external model. Results can include token counts, timestamps, model names, and stable session keys. TokTock hashes the original session IDs. The same ID for a provider produces the same key, so queries can be linked.

The server never returns project names, log paths, or conversation text. To keep internal model names private, press `4` and enable the option to hide model names in MCP. You can also set `hide_models = true` under `[mcp]` in `config/config.toml`. After you save, the next query returns an empty `by_model` list where applicable. Requests with a `model` filter fail. Provider totals remain available.

The server offers six queries. Clients cannot read arbitrary files, start scans, change settings, install updates, or run commands through these tools. Each database read uses a read-only connection and a transaction. The optional quota query uses the official CLI to verify the active account. Standard output carries only [MCP JSON-RPC messages over stdio](https://modelcontextprotocol.io/specification/2025-11-25/basic/transports).

## Connect a Windows client

Open PowerShell in the extracted `TokTock-Windows-x64` folder. Store the absolute path in `$exe`, create the database, and check the scan.

```powershell
$exe = (Resolve-Path .\toktock.exe).Path
& $exe scan
& $exe doctor
```

If you use a custom home, pass it to each command. For example, run `& $exe --home "C:\TokTockData" scan` and `& $exe --home "C:\TokTockData" doctor`. In the registration commands below, use `$exe --home "C:\TokTockData" mcp` after `--`.

Choose the client you use. Check any existing registration named `toktock` before adding one. If you move the application, update the registered executable path.

### Codex CLI

Run these commands in the same PowerShell session.

```powershell
codex mcp add toktock -- $exe mcp
codex mcp list
```

To remove the registration, run `codex mcp remove toktock`. See [Codex MCP settings](https://learn.chatgpt.com/docs/extend/mcp?surface=cli).

### Claude Code

In the same PowerShell session, switch to the project folder. The `local` scope limits this registration to your account in that project.

```powershell
claude mcp add --transport stdio --scope local toktock -- $exe mcp
claude mcp get toktock
```

To remove the registration, run `claude mcp remove --scope local toktock` in that project. See [Claude Code MCP settings](https://code.claude.com/docs/en/mcp).

## Tools and arguments

Each tool accepts a JSON object. Unknown fields are invalid.

| Tool | Arguments | Result |
|---|---|---|
| `get_usage_summary` | Optional `period` and filters | `totals`, `by_provider`, and `by_model`. The model limit comes from `ui.max_models`. |
| `get_usage_by_model` | Optional `period`, filters, and integer `limit` from 1 to 100. The default is 10. | `totals`, `by_model`, and `unknown_ratio` |
| `get_usage_timeseries` | Required `from`, `to`, and `granularity`. Filters are optional. | `granularity`, `buckets`, and `data_gaps` |
| `get_session_usage` | Required `session_key` and optional `provider` | `session` with totals, data quality, parent and child details, known times, and undated usage |
| `get_collection_status` | `{}` | `collection` with the latest scan, changes, read failures, malformed or unsupported records, duplicate counts, and undated usage |
| `get_codex_quota_status` | `{}` | Current account's saved `weekly` and `short_term` limits, `captured_at`, status and permission fields |
| `get_codex_account_usage` | `{}` | Current account's saved token summary, daily buckets, source, coverage and freshness |

### Codex quota

The additive `forecast` field includes `weekly` and `short_term` projections. Each includes the voluntary cap, evidence state, observed paces and their UTC Unix-second bounds, budget and predicted arrivals. Arrival states distinguish `unknown`, `reached`, `before_reset` with `at_unix`, and `not_before_reset`. The optional `adaptive_weekly` and `adaptive_short_term` fields are null until opted in and supported by comparable history. Scenario values are conditional and have no probability. Plan limits are percentage points and apply up to the confirmed reset.


Call `{"name":"get_codex_quota_status","arguments":{}}` through `tools/call`. This works without the dashboard or a token scan. To populate the separate quota database, [enable Codex limits](documentation.md#check-codex-limits), then run `.\toktock.exe quota --refresh` or open the dashboard. Subsequent queries use the latest stored reading for the verified user and workspace.

With the feature off, the tool returns `unavailable` without starting Codex. With it on, TokTock can run the official CLI to verify the account. Codex may contact its own account service to resolve workspace routing. MCP sends no quota reads, accepts no account selector or refresh flag, and never changes the model or task. Calls can share one identity connection. It closes after 30 idle seconds. No raw provider response, account key, email, user ID, workspace ID or authentication data appears in the result.

| Field | Meaning |
|---|---|
| `weekly` and `short_term` | Seven-day and five-hour objects. Each has `used_percent`, `remaining_percent`, `resets_at` and `remaining_seconds`. A missing window has four nulls. Check each field individually. |
| `captured_at`, `as_of_utc` | Time of the last successful read and time of this query. All timestamps in the result use UTC RFC 3339. |
| `status` | `available` for at least one usable, current percentage. `stale` for an older or failed reading with a verified value. `unavailable` for disabled, unsupported, signed-out, unverified or absent data. `error` for a transport, protocol or store failure without a usable value. |
| `stale`, `message` | Boolean derived from `status` and an optional fixed explanation. Treat old permission data as historical too. |
| `ordinary_usage_allowed`, `rate_limit_reached_type` | Optional direct service signals. The second is a recognized reason or `unknown` for an unfamiliar reason. An absent signal stays null. |
| `timezone` | Display setting. `period_start_utc`, `period_end_utc`, `last_scan_utc` and `data_quality` are null for this tool. |

For a 68% reading, `remaining_percent` is 32. The countdown is the nonnegative difference between the supplied reset and the current UTC second. A passed reset marks the reading stale. It cannot restore capacity. The same applies to failed refreshes, clock rollback or a reading three refresh intervals old. If scope verification fails, TokTock hides all values even if a previous reading exists.

### Codex account usage

Call `{"name":"get_codex_account_usage","arguments":{}}` through `tools/call`. [Enable Codex account usage](documentation.md#read-codex-account-usage) and open the dashboard or run `.\toktock.exe quota --refresh` to populate the cache. The MCP tool reads the cache after verifying the active user and workspace. It accepts no account selector, date filter or refresh flag. With the switch off, it returns `unavailable` without starting Codex. The tool never requests a fresh usage reading.

| Field | Meaning |
|---|---|
| `source`, `method`, `precision`, `scope` | `codex_app_server`, `account/usage/read`, `service_reported` and `codex_account`. Values use the service's counting rules. |
| `coverage` | The `codex_cli`, `codex_cloud` and `chatgpt_chat` fields are null because inclusion in the token aggregate is unverified. |
| `summary` | Nullable `lifetime_tokens`, `peak_daily_tokens`, `longest_running_turn_sec`, `current_streak_days` and `longest_streak_days`. |
| `daily_usage_buckets` | Null if absent, otherwise rows ordered by `start_date`. A row's `tokens` may be null. Zero is an explicit reported value. |
| `first_bucket_date`, `last_bucket_date` | First and last reported bucket dates, inclusive. Gaps may occur inside the range. The service's date strings keep their original calendar dates. |
| `captured_at`, `as_of_utc` | Last successful capture and query time in UTC. `timezone`, `period_start_utc`, `period_end_utc`, `last_scan_utc` and `data_quality` are null. |
| `status`, `stale`, `message` | `available` when a usable reading is current, `stale` after a failed refresh or three refresh intervals, and `unavailable` or `error` when no usable reading can be shown. A future capture time also makes the result stale. |

Each capture replaces the previous snapshot for that user and workspace. Adding the buckets to the lifetime count or to local log totals can count the same usage twice. The server publishes no thread estimates or task and model breakdowns in this tool.

### Filters and time ranges

The first three tools accept `timezone`, `provider`, and `model`. Defaults include all providers and models in the configured time zone. Temporary dashboard filters have no effect.

- `timezone` takes an IANA name such as `Asia/Tokyo` or `America/New_York`.
- `provider` accepts `codex` or `claude_code`.
- `model` requires an exact name with 1 to 96 ASCII letters, digits, or characters in `._-+:`. TokTock rejects names with known credential prefixes.
- `period` accepts `today` by default, `week` starting Monday, `month` starting on the first, or `custom`. For the two tools with `period`, supply both `from` and `to` only for `custom`.
- `from` is inclusive and `to` is exclusive. Supply RFC 3339 timestamps with `Z` or a UTC offset. The end must follow the start by at most 3,660 days.

The time series tool always requires explicit bounds. Set `granularity` to `hour`, `day`, `week`, or `month`. Buckets follow boundaries in the selected time zone. The first and last buckets stop at the requested bounds. The maximum is 1,500 buckets.

Each bucket has `start`, `end`, `total`, and `events`. A zero can mean no activity or missing logs. Check `data_gaps.empty_buckets` for empty intervals and `data_gaps.collection_gaps` for gaps detected across the database.

### Session keys

Run `.\toktock.exe sessions --limit 20` to list recent keys. Each `session_key` has 32 lowercase hexadecimal characters. Responses with no session ID stay out of the session list. They still count toward calendar totals when the time is known.

The `session` object includes `provider`, `session_key`, `agent`, `parent_key`, `first_event_utc`, `last_event_utc`, `undated_events`, `undated_tokens`, and `totals`. The `agent` value is `root`, `child`, or `unknown`. Session totals include undated responses.

## Example query

Use this JSON object as the `params` of `tools/call`. It requests daily Codex totals for May 1 through May 7, 2026, in Japan. The exclusive end is midnight on May 8.

```json
{
	"name": "get_usage_timeseries",
	"arguments": {
		"from": "2026-05-01T00:00:00+09:00",
		"to": "2026-05-08T00:00:00+09:00",
		"timezone": "Asia/Tokyo",
		"granularity": "day",
		"provider": "codex"
	}
}
```

## Read the results

Each response contains the same JSON in `structuredContent` and as a string in `content[0].text`. The following fields describe the five token and scan queries. [Quota status](#codex-quota) has separate freshness rules.

| Field | Meaning |
|---|---|
| `as_of_utc`, `timezone` | Query time and the time zone used for the calculation |
| `period_start_utc`, `period_end_utc` | Inclusive start and exclusive end. Both are `null` for collection status. For a session, they span the first known event through one millisecond after the last. Both are `null` if all times are unknown. |
| `last_scan_utc`, `stale` | Latest scan time and a freshness flag. The flag is `true` before the first successful scan or when the last success is older than twice the refresh interval plus 5 seconds. The default threshold is 35 seconds. |
| `data_quality` | Counts across the entire database, even for a filtered query |

`totals` reports `input_uncached`, `cache_read`, `cache_write`, `output`, and their sum in `total`. The `output` count already includes `reasoning`. The response count is `events`, with quality counts in `confirmed`, `derived`, `partial`, and `unknown`.

Each breakdown row has `name`, `total`, `share`, and `is_other`. Rows beyond the limit form one additional row with `is_other = true`. Both `share` and `unknown_ratio` are fractions between 0 and 1. The latter is the fraction of tokens with an unknown model.

The following quality fields help explain differences between totals.

- `turn_model_events` counts Codex responses whose model came from the turn settings. `unknown_model_events` counts responses without a known model. Under `totals`, these counts apply to the query. Under `data_quality`, they apply to all records.
- `undated_tokens` counts usage with no timestamp. `excluded_tokens` counts cumulative differences that TokTock could not assign to a response. `unallocated_tokens` counts possible duplicates held back. Do not add these amounts to calendar totals.
- `retained_files` counts files absent from the last scan whose previous records still contribute. Several warnings in `collection_warnings` can refer to one response.

## Errors and limits

TokTock uses [the official Rust SDK](https://github.com/modelcontextprotocol/rust-sdk), `rmcp` 3.16.0. Each input line can contain up to 64 KiB. The SDK can discard longer lines without replying. The maximum tool result is 512 KiB.

Unknown tools and methods return JSON-RPC errors. Invalid arguments, exceeded limits, and an uninitialized database produce `isError = true` with a `message`. For a missing token database, run `.\toktock.exe scan` and retry. If the problem persists, run `.\toktock.exe doctor` with the same home as the client.

## Client tests

[Version 0.2.0 compatibility tests](ACCEPTANCE.md) covered registration and removal with Codex CLI 0.172.0-alpha.2 and Claude Code 2.1.353. The tests compared results for all six tools with quota checks off on Linux and with Windows binaries under Wine 10.

The Claude Code test blocked external traffic and supplied synthetic responses using the [streaming protocol](https://platform.claude.com/docs/en/build-with-claude/streaming). It checked the client's actual requests and the tool results. Those tests did not use native Windows or a live external AI model.
