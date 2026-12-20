# How TokTock counts tokens in session logs

On 2026-12-19, we checked how to count each response once. TokTock prefers per-response records in Codex logs. For Claude Code, it counts usage once per message ID. The two formats account for cached input differently.

## Codex CLI

The [Codex JSONL example](https://github.com/openai/codex/blob/8aedba0c4f5e0f52abb8e49388d9cc8b1f84ec1e/codex-rs/history/src/tests.rs#L1084-L1118) sets the outer `type` to `token_usage_record`. The `payload` contains the response ID, thread, turn, and usage. TokTock reads the `timestamp` on the [RolloutLine](https://github.com/openai/codex/blob/8aedba0c4f5e0f52abb8e49388d9cc8b1f84ec1e/codex-rs/history/src/lib.rs#L698-L708).

| Version reviewed | Available fields | How TokTock counts them |
|---|---|---|
| [rust-v0.77.0](https://github.com/openai/codex/blob/112f40e91c12af0f7146d7e03f20283516a8af0b/codex-rs/protocol/src/protocol.rs#L848-L898) | In an `event_msg` of type `token_count`, `info.total_token_usage` is cumulative. `last_token_usage` is the latest increment. | Add nothing if the cumulative total stays the same. If the increment is missing, subtract the previous cumulative total. |
| [rust-v0.172.0](https://github.com/openai/codex/blob/3d86e43b075adeba2193ec5c22ac92f55afd82e6/codex-rs/protocol/src/protocol.rs#L2599-L2644) | Each `token_usage_record` stores `usage` for one response. This version has no `model` field on the record. | Match by response ID first. If the model comes from a matching thread and turn, record that source separately. |
| [main 8aedba0](https://github.com/openai/codex/blob/8aedba0c4f5e0f52abb8e49388d9cc8b1f84ec1e/codex-rs/core/src/state/session.rs#L264-L306) | The record adds `model`. The counters `turn_token_usage` and `thread_token_usage` track the turn and thread totals. | Use both counters for reconciliation. Add only `usage`. |

The [rollout retention policy](https://github.com/openai/codex/blob/8aedba0c4f5e0f52abb8e49388d9cc8b1f84ec1e/codex-rs/rollout/src/policy.rs) allows both record formats in one file. In the [Codex resume test](https://github.com/openai/codex/blob/8aedba0c4f5e0f52abb8e49388d9cc8b1f84ec1e/codex-rs/core/tests/suite/token_usage_rollout.rs), the responses contain 120, 80, and 30 tokens. The thread counters read 120, 200, and 230. The total is 230. [Symphony's accounting notes](https://github.com/openai/symphony/blob/be10a1b79df723d6d7612b5651c8522704dafb2e/elixir/docs/token_accounting.md) also distinguish increments from cumulative values.

In the [Codex conversion test](https://github.com/openai/codex/blob/8aedba0c4f5e0f52abb8e49388d9cc8b1f84ec1e/codex-rs/codex-api/src/sse/responses.rs#L1040-L1068), 100 input tokens include 40 cache reads and 60 cache writes. The 10 output tokens include 5 reasoning tokens. The total is 110. TokTock flags a cache breakdown that exceeds input. [Context re-estimation](https://github.com/openai/codex/blob/8aedba0c4f5e0f52abb8e49388d9cc8b1f84ec1e/codex-rs/core/src/session/mod.rs#L6667-L6707) can set `total_tokens` even when input and output are zero. TokTock excludes records that report only a total.

[Inherited history](https://github.com/openai/codex/blob/8aedba0c4f5e0f52abb8e49388d9cc8b1f84ec1e/codex-rs/core/src/agent/control_tests.rs#L2981-L3117) requires separate attribution for parents and children. TokTock removes duplicate copies of the same response. Codex also stores [compressed history](https://github.com/openai/codex/blob/8aedba0c4f5e0f52abb8e49388d9cc8b1f84ec1e/codex-rs/rollout/src/compression.rs#L63-L110) in `.jsonl.zst` files.

## Claude Code

The [session storage guide](https://code.claude.com/docs/en/how-claude-code-works) and [SubagentStop documentation](https://code.claude.com/docs/en/hooks#subagentstop) place sessions under `~/.claude/projects/` by default and child logs under `subagents/`. TokTock excludes task totals recorded by the parent.

The [Python SDK session reader](https://github.com/anthropics/claude-agent-sdk-python/blob/a1ee24436e8d3e16ef8ae070d48df18142621372/src/claude_agent_sdk/_internal/sessions.py#L1118-L1150) shows that one response can produce multiple `assistant` lines. Each line can have a distinct `uuid` and share the same `message.id`. TokTock provisionally matches on `requestId` when `message.id` is missing.

We checked the [SDK usage example](https://github.com/anthropics/claude-agent-sdk-python/blob/a1ee24436e8d3e16ef8ae070d48df18142621372/tests/test_message_parser.py#L414-L455) against the [API rules for cached input](https://platform.claude.com/docs/en/build-with-claude/prompt-caching). A response with 100 ordinary input tokens, 2,000 cache reads, 500 cache writes, and 50 output tokens totals 2,650. TokTock counts cache creation once and excludes its subtotals.

## Logs written by the official CLIs

We prepared fixed responses using the [Codex response tests](https://github.com/openai/codex/blob/8aedba0c4f5e0f52abb8e49388d9cc8b1f84ec1e/codex-rs/core/tests/common/responses.rs#L885-L942) and the [Claude streaming specification](https://platform.claude.com/docs/en/build-with-claude/streaming). The `scripts/native_logs.py` test blocked external traffic. A local server returned one response per CLI on Linux and on Windows x64 binaries running under Wine 10. The test used no external model, user settings, or user credentials.

- Codex CLI 0.172.0-alpha.2 wrote one `token_usage_record` and one `token_count`. The first record lacked a model name. The values of `session_meta.id` and `thread_id` matched. The response's `turn_id` also matched `turn_context.turn_id`, so TokTock used the model specified for that turn. The total was 110.
- Claude Code 2.1.353 saved two text blocks as two `assistant` lines with one message ID. The total was 2,650. TokTock excluded `api-request`, its `-route`, `-blob`, and `-shape` variants, `atis-latch`, and `cost-state`. These records describe activity outside the response itself.
- We read each set of logs with both the Linux build and the Windows build of TokTock under Wine. All four combinations returned two responses and 2,760 tokens after restart and after full verification. We searched TokTock's storage for the test prompt, response text, dummy credential, and temporary directory path. Neither UTF-8 nor UTF-16LE searches found a match.

The Windows Codex CLI hit a lock failure with OS error 33 when creating an installation ID under Wine. Following the [Codex installation ID reuse test](https://github.com/openai/codex/blob/8aedba0c4f5e0f52abb8e49388d9cc8b1f84ec1e/codex-rs/runtime-agent-instance/src/installation_id.rs#L116-L143), we supplied a fresh UUID in a temporary folder for each run. This workaround applied only to the test environment. We never read or changed the user's installation ID.

## Matching rules and limitations

### Overlapping Codex records

TokTock compares response IDs, cumulative ranges, usage, and timestamps. If the cumulative position is missing, candidates must share a session, a counter reset interval, a total, and an output count. When both timestamps are present, they must be within 5 seconds of each other. TokTock pairs the nearest records one to one. The 5-second window is a TokTock assumption. The provider gives no timing guarantee. Diagnostics show the count and token volume of potential duplicates withheld from totals.

Without a session ID, TokTock skips cross-file comparisons of cumulative counts. It omits these records from the session list and reports their count in diagnostics. If the first cumulative count exceeds the latest increment, only the increment counts. If the first record contains only a cumulative total and the starting state is unknown, TokTock marks it `partial`.

### Claude Code corrections

If Claude Code corrects output from 9 to 4 tokens, TokTock uses 4. Taking the maximum would overcount by 5. TokTock favors records with a `stop_reason` and fewer missing fields. Within one file, the later line wins a tie. Across copies, TokTock also checks timestamps. We found no published guarantee about correction order.

When several `message.id` values share a `requestId`, TokTock keeps each identified response and withholds lines that contain only the request ID.

### Timestamps and model attribution

Responses without timestamps stay out of calendar totals. TokTock never infers a usage date from the file modification time.

TokTock prefers the model on a Codex response. Only when a `token_usage_record` lacks a name can TokTock use the model from a `turn_context` with matching thread and turn IDs. Legacy `token_count` records can refer to the active turn even without a turn ID. TokTock clears the previous model when a turn starts, ends, or stops early. Without evidence, the model stays `unknown`.

The model requested for a turn may differ from the model the service used. TokTock counts responses attributed this way in `turn_model_events` and marks their quality as `derived` or `partial`.

### Coverage

The default log folders in Codex Cloud contained no user logs. The user's CLI versions, output settings, and actual write order remain unverified. To investigate a new format, reproduce it with field names and synthetic values. Leave message bodies out of the example.

## Codex account limits, investigated for 0.2.0

Token events and Codex's account limits measure different things. TokTock uses neither token totals nor session log hints to infer a percentage, a reset, or permission to run.

- [App Server README, main at inspection](https://github.com/openai/codex/blob/07dbaa63b2fbff7a0e8540b8ac07541613435d9f/codex-rs/app-server/README.md#account-identity) describes the nullable ChatGPT user ID, experimental workspace routing, and account updates. Its [provider section](https://github.com/openai/codex/blob/07dbaa63b2fbff7a0e8540b8ac07541613435d9f/codex-rs/app-server/README.md#provider-spend-in-account-usage-reads) allows a custom usage service in newer builds. Model providers, selected profiles and gateway overrides matter even without a thread.
- Codex CLI 0.172.0-alpha.2 reports both `--stdio` and `--listen stdio://`. Generated TypeScript (with and without `--experimental`) and JSON Schema confirm `initialize`, `initialized`, `config/read`, `account/read` and `account/rateLimits/read`. The installed usage request supports `excludeResetCreditDetails` and `supportsLunaReserve`, with no thread selector. Request only the former, set to true. See the [versioned implementation](https://github.com/openai/codex/blob/3abf31016e5dce07567454292571151829135df0/codex-rs/app-server/src/request_processors/account_processor.rs#L1205-L1307).
- [Account types](https://github.com/openai/codex/blob/3abf31016e5dce07567454292571151829135df0/codex-rs/app-server-protocol/src/protocol/v2/account.rs) define integer percentages, durations in minutes and UTC Unix reset seconds. The compatibility bucket can be the first other bucket. Use the named map first. The [official test](https://github.com/openai/codex/blob/3abf31016e5dce07567454292571151829135df0/codex-rs/app-server/tests/suite/v2/rate_limits.rs#L268-L346) includes additional IDs and nonstandard durations. A sparse `account/rateLimits/updated` notification lacks full ownership and permission data. It can prompt a new read, never replace a snapshot.
- The [active managed session list](https://github.com/openai/codex/blob/3abf31016e5dce07567454292571151829135df0/codex-rs/app-server/src/request_processors/account_processor/workspace_switching.rs#L14-L95) can return user and selected workspace IDs without refreshing workspace metadata. [Auth state is cached by Codex](https://github.com/openai/codex/blob/3abf31016e5dce07567454292571151829135df0/codex-rs/login/src/auth/manager.rs#L2229-L2236). A new connection may be needed after external sign-in changes.
- The installed process was run with a temporary empty home, no network and no credentials. The handshake succeeded. The default provider field was null, the managed session list was empty, and the account, user ID and routing fields were null. A signed-out usage read returned RPC error -32600. Closing stdin gave exit code 0. A synthetic custom provider was distinguishable in config and did not require OpenAI authentication. No personal login, raw RPC capture or live plan was used.
