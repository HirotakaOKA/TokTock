# How TokTock stores and displays usage

The collector reads each log line, selects the fields it needs, and normalizes them. SQLite stores counts, usage, timestamps, validated model names, identifier digests, and source categories. It excludes message bodies and raw paths. The configuration file retains collection paths that you enter manually.

The terminal and MCP share the same aggregation code. It takes a time range and filters and returns the matching totals and breakdowns.

## Runtime and platform support

Rust and [rusqlite](https://docs.rs/rusqlite/) with the `bundled` feature let the Windows x64 build run without a separate runtime. TokTock stores timestamps in UTC and uses [Jiff 1.1.1](https://docs.rs/jiff/1.1.1/jiff/) to convert them to local time. [Ratatui](https://ratatui.rs/) draws the interface, [Crossterm](https://docs.rs/crossterm/latest/crossterm/event/) handles input, and the [official Rust MCP SDK](https://github.com/modelcontextprotocol/rust-sdk) handles stdio. Platform-specific code handles terminal I/O, storage locations, file operations, and updates. `Cargo.lock` pins the dependency versions.

Tests in a Linux pseudoterminal covered mouse movement, focus loss and recovery, resizing, and the quit key with Crossterm 0.29.0. The build included SQLite 3.55.0. Hover behavior in Windows Terminal requires a separate check.

## Calendar boundaries

The TUI, CLI, and MCP share `src/clock.rs` and `src/aggregate.rs`. The executable embeds [IANA 2026f](https://data.iana.org/time-zones/tzdb/NEWS) through `jiff-tzdb` 1.0.0. Named zones work without an OS time zone setting or an external data file. For Japan, use `Asia/Tokyo`. Changes to local time rules require an app release with updated zone data.

Today, the week starting on Monday, and the month starting on the first all follow local dates. If midnight does not exist, the day starts at its first valid instant. If midnight occurs twice, the earlier instant starts the day. Hourly charts also split a bucket when the UTC offset changes between hours.

The cases in `tests/periods.rs` include a skipped date in Samoa, a half-hour daylight saving change, and three Canadian cities whose time rules changed in 2026.

SQLite stores Unix timestamps in UTC, rounded down to milliseconds. Queries round both bounds up to milliseconds. They include the start and exclude the end. Responses without timestamps appear in diagnostics and stay out of period totals.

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
