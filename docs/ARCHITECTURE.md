# How TokTock stores and displays usage

The collector reads each log line, selects the fields it needs, and normalizes them. SQLite stores counts, usage, timestamps, validated model names, identifier digests, and source categories. It excludes message bodies and raw paths. The configuration file retains collection paths that you enter manually.

The terminal and MCP share the same aggregation code. It takes a time range and filters and returns the matching totals and breakdowns.

## Runtime and platform support

Rust and [rusqlite](https://docs.rs/rusqlite/) with the `bundled` feature let the Windows x64 build run without a separate runtime. TokTock stores timestamps in UTC and uses [Jiff 1.1.1](https://docs.rs/jiff/1.1.1/jiff/) to convert them to local time. [Ratatui](https://ratatui.rs/) draws the interface, [Crossterm](https://docs.rs/crossterm/latest/crossterm/event/) handles input, and the [official Rust MCP SDK](https://github.com/modelcontextprotocol/rust-sdk) handles stdio. Platform-specific code handles terminal I/O, storage locations, file operations, and updates. `Cargo.lock` pins the dependency versions.

Tests in a Linux pseudoterminal covered mouse movement, focus loss and recovery, resizing, and the quit key with Crossterm 0.29.0. The build included SQLite 3.55.0. Hover behavior in Windows Terminal requires a separate check.

## Logo motion in 0.2.1

The ordinary Ratatui layout draws the resting logo and decides whether the whole mark fits. `src/tui/render/wordmark.rs` shares the existing masks, horizontal palette and half-block encoder between the static and moving paths. Each T has a six-column slot. Each letter in the long mark has nine columns. Guard columns belong to one letter each. The largest temporary coverage layer holds 9 × 10 half-cell dots.

For each letter, subtract its delay from the monotonic elapsed time and divide by its duration. Inside that interval, the depth is `sin(2πq) × sin²(πq) × 8/(3√3)`. The factor normalizes the peak to one. Outside the interval the depth is zero. Scale the source rectangles around the midpoint of the original letter. The shadow uses the same mask with 70% of the scale change and a bottom-right anchor. The center of each source dot stays inside the allowed height at the default settings. The rasterizer clips fractional coverage at the slot boundary. Composing partial edge coverage over the shadow makes small size changes visible even on the four-dot Ts. Full dots retain the original palette. There is no rotation.

`src/tui/render/motion.rs` saves the live resting cells and reuses two patch buffers, 12 × 3 or 63 × 5 cells each. Every tick starts from the resting patch. Ratatui computes which cells changed and the existing backend writes those cells. During normal dashboard updates the full renderer skips this patch. Interruptions force a repair of its visible cells. At completion the saved cells replace the last moving patch and the buffers are released.

The event loop adds the next deadline only while a run is active. A late wake uses elapsed time directly and skips missed frames. The default runs last 790 and 1,290 ms. Focus loss, an overlay, a layout change or a hidden logo can cancel a run. The normal data refresh, countdown and idle timeout remain independent. No extra worker, font, media decoder, network request or database access is needed.

## Codex limits in 0.2.0

The [protocol research](LOG_FORMAT_RESEARCH.md#codex-account-limits-investigated-for-020) documents the installed version and the matching upstream source. The opt-in collector lives in `src/quota/`. It shares no counters, scans, filters or calendar boundaries with the token index. The UI receives a single replaceable value and sends refresh requests. It never waits on RPC or SQLite on the drawing thread.

### Account and provider checks

1. Resolve a trusted Codex installation from absolute `PATH` entries and launch `codex app-server --stdio` directly. For Codex limits on Windows, use the official Codex app registered to the current Windows user as a fallback when there is no PATH candidate or the initial account check confirms an older response format. Check the Codex home when switching candidates. Disable analytics, telemetry exporters, apps, plugins, remote control and update checks through process overrides. Pass selected system settings and the optional absolute `CODEX_HOME`. Reject conflicting API identity and endpoint overrides. Codex retains control of authentication and routing.
2. Send `initialize` with experimental account fields, then `initialized`. Use `config/read` to check the built-in provider, profile and base URLs. Verify the active managed user and selected workspace through `accountSession/list` and `account/read`. For limits only, a CLI without `accountSession/list` can supply the complete identity through `account/read`. Require the active ChatGPT identity, an official routing origin and consistent identifiers. The routing-ready notification triggers another read on the same connection.
3. Select the cached row with a domain-separated BLAKE3 digest of the workspace digest and user identifier. Do not use an email, raw user ID, account name, most recent row across all owners or account selection from an MCP client.
4. On a refresh, acquire the per-home lock and request `account/rateLimits/read`. When the reply includes an account ID, check it against the verified workspace. Recheck the provider, user, workspace and routing origin on the same connection before accepting a response. A failed usage read can leave the prior value visible as stale only after scope verification. A lost connection or identity change clears the display until verification succeeds.

The client ignores provider text in errors. It discards stderr, emails, limit names and raw replies. Limit IDs must meet the same length, character and credential-prefix checks as public model identifiers. An invalid ID prevents saving that reply. It listens for account changes and watches the Codex home directory for changes to the login or configuration filenames without opening the credentials file. A filesystem event can be missed, especially with external system credential stores. Restart clients after an external account or provider switch. Missing identifiers or unsupported experimental methods leave values unavailable.

### Timing and storage

- Keep one healthy pipe per interactive dashboard. A bounded reply channel and a separate reader enforce a 1 MiB frame limit and RPC timeouts. Account verification allows extra time for routing discovery. The worker coalesces quota notifications and asks for a complete reading, with a five-second minimum delay after a read for notification-driven checks. It never treats a partial notification as a complete window set.
- Refresh at startup, on request and every 300 seconds by default. Timeouts and crashes back off from five seconds to 15 minutes. Missing prerequisites wait at least the configured interval. Close stdin on exit, allow a short grace period, then stop and reap a stuck child. The [MCP verifier](MCP_CONTRACT.md#codex-quota) performs identity checks and cache reads only. It drops its connection after 30 idle seconds.
- Use `rateLimitsByLimitId.codex` first. A compatibility response can supply the explicit Codex bucket, or a legacy unnamed single bucket when there is no map. Never add different limit IDs. Both slots can hold either known duration. Exactly one 10,080-minute window is weekly and exactly one 300-minute window is short term. Keep unrecognized durations and other buckets in history. Ambiguous duplicates stay out of the display.
- `data/codex-quota.sqlite` has its own application ID and schema version 1. The token schema stays at version 4. A transaction stores snapshots and child windows together, including service percentages and UTC Unix seconds. The `quota_history` view exposes observations for later analysis. Consecutive identical snapshots keep the first observation and advance only the capture time when needed. A failed refresh flags the previous reading without moving its time. Each successful save trims expired history.
- Compute remaining capacity and time on demand. A reset reaching zero makes the observation stale until Codex responds. The renderer never synthesizes a new usage value. `ordinaryUsageAllowed` and known `rateLimitReachedType` reasons remain separate from display thresholds.

## Calendar boundaries

The TUI, CLI, and MCP share `src/clock.rs` and `src/aggregate.rs`. The executable embeds [IANA 2026f](https://data.iana.org/time-zones/tzdb/NEWS) through `jiff-tzdb` 1.0.0. Named zones work without an OS time zone setting or an external data file. For Japan, use `Asia/Tokyo`. Changes to local time rules require an app release with updated zone data.

Today, the week starting on Monday, and the month starting on the first all follow local dates. If midnight does not exist, the day starts at its first valid instant. If midnight occurs twice, the earlier instant starts the day. Hourly charts also split a bucket when the UTC offset changes between hours.

The cases in `tests/periods.rs` include a skipped date in Samoa, a half-hour daylight saving change, and three Canadian cities whose time rules changed in 2026.

The token index stores Unix timestamps in UTC, rounded down to milliseconds. Queries round both bounds up to milliseconds. They include the start and exclude the end. Responses without timestamps appear in diagnostics and stay out of period totals.

## Collection and deduplication

Adding file totals would count copied histories twice. Keeping only one row per response would lose the alternative source if the selected file disappeared. TokTock keeps each file's records and selects one record per response for aggregation. It commits the selection and the read offset in one transaction.

| Case | Design A | Design B | Implemented behavior |
|---|---|---|---|
| Restart | Verify the entire processed prefix. | Check the boundary and run periodic audits. | Verify the processed prefix on append. |
| Copies | Match responses and cumulative ranges. | Prefer responses and check for overlapping totals. | Prefer response records. Withhold likely duplicates and show them in diagnostics. |
| Corrections | Take the last complete line. | Prefer a finalized response. | Prioritize the final marker, then quality. For Codex records at the same time, prefer an explicit model. Within one file, use the later line to break a tie. |
| Deletion | Remove records after a successful directory scan. | Keep the last result if the file is unreadable. | Distinguish a failed scan from a confirmed deletion. |
| Work per scan | Read more data to detect changes sooner. | Add background verification with more complex scheduling. | Use metadata to skip unchanged files. Allow a manual full check. |

Both design proposals used the same model configuration. No other vendor reviewed them. Tests covered rescans, corrections, deletion, and forced process termination.

## Model provenance and migrations

Schema version 4 added `records.model_from_turn`. The count of responses attributed to a turn uses the `usage` view, which includes only the records selected for aggregation.

Each file's checkpoint stores the parser version. The first scan with parser version 5 rereads unchanged logs too. If a file is unavailable, TokTock keeps the previous result. Totals can therefore include results from the older parser until the file becomes readable. MCP and the aggregation commands leave the schema unchanged.

## Concurrency and recovery

The collector and display use separate SQLite connections in [write-ahead logging mode](https://www.sqlite.org/wal.html). An OS file lock on `data/collector.lock` permits one collector at a time. TokTock waits up to 3 seconds if SQLite is busy. MCP opens the database read-only and uses a consistent snapshot for each query.

While TokTock is running, keep the database and its `-wal` and `-shm` files together. Do not move them individually.

## File ownership and access

On Windows, [GetDriveTypeW](https://learn.microsoft.com/en-us/windows/win32/api/fileapi/nf-fileapi-getdrivetypew) excludes network drives. After opening a log, TokTock calls [GetSecurityInfo](https://learn.microsoft.com/en-us/windows/win32/api/aclapi/nf-aclapi-getsecurityinfo) on the same handle to obtain the owner's security identifier (SID). It uses [GetTokenInformation](https://learn.microsoft.com/en-us/windows/win32/api/securitybaseapi/nf-securitybaseapi-gettokeninformation) to identify the process user and [EqualSid](https://learn.microsoft.com/en-us/windows/win32/api/securitybaseapi/nf-securitybaseapi-equalsid) to compare the SIDs. On Linux, it checks the open file's owner UID against the process's effective UID.

TokTock checks ownership when it opens a log for reading. If it cannot read the file, it keeps the last totals and reports the problem in diagnostics. These checks assume trusted local directories. They cannot prevent changes by the same account or the substitution of a parent directory.

## File replacements and incremental reads

On Windows, [GetFileInformationByHandleEx](https://learn.microsoft.com/en-us/windows/win32/api/winbase/nf-winbase-getfileinformationbyhandleex) returns the [file ID and volume information](https://learn.microsoft.com/en-us/windows/win32/api/winbase/ns-winbase-file_id_info). If the 128-bit ID is unavailable, TokTock uses the file index from [GetFileInformationByHandle](https://learn.microsoft.com/en-us/windows/win32/api/fileapi/nf-fileapi-getfileinformationbyhandle). It includes [ChangeTime](https://learn.microsoft.com/en-us/windows/win32/api/winbase/ns-winbase-file_basic_info) when available and stores only a hash of the identifying information. On Linux, it uses the device number, inode number, and status change time.

A normal scan skips content if the file identity, modification time, size, and parser version all match. When a file grows, TokTock verifies the entire committed prefix. Even after a replacement, it resumes at the saved offset only if that prefix matches. A change during the read rolls back the update for that file.

A file system with coarse timestamps can leave all these fields unchanged after an edit. Run `scan --verify` to recheck the full contents without retaining message bodies.
