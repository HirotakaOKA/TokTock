# TokTock user guide

TokTock 0.1.2 is a portable preview for Windows x64. It reads usage from local Codex CLI and Claude Code session logs. Normal scans work offline. The dashboard collects changes while it runs and catches up on the next launch.

## Start and exit

Follow the [first launch instructions](README.md#start-on-windows) or [keep your existing settings and database](docs/UPDATES.md#upgrade-from-an-offline-zip). Open PowerShell in the extracted folder and run `.\toktock.exe`. You can use Windows Terminal with a standard user account. Allow time for the first scan if you have many logs.

Press `q` to exit. If you are typing in a field, press `Esc` first.

## Read usage

The compact view shows token totals for three overlapping periods. The default time zone is `Asia/Tokyo`. **Today** starts at midnight, **Week** at midnight on Monday, and **Month** at midnight on the first. Each period ends just before the next one starts. Adding the three totals would count some usage more than once.

The time in the upper right is the latest scan time. If you see `!`, press `d` to check **Diagnostics**.

### How TokTock counts tokens

The total is uncached input plus cache reads, cache writes, and output. Codex includes cached tokens in input, so TokTock separates them before it adds the counts. Claude Code reports regular input, cache creation, and cache reads separately. Output already includes reasoning tokens.

TokTock reconciles Codex cumulative and incremental counts and checks for repeated Claude Code responses. Records without timestamps stay out of calendar totals. TokTock never substitutes a file's modification time. **Diagnostics** shows the number of undated responses and their token count.

`K` means thousand, `M` means million, and `B` means billion. These figures describe recorded usage. They cannot determine charges or how much quota remains.

### Model shares and charts

By default, the compact view shows this week's top two models and groups the rest under **Other**. Each percentage uses the filtered period total, including usage with unknown models. Rounded percentages can add up to slightly more or less than 100%.

The bar segments follow the order of the names. A small share can round down to zero cells, so check the percentage beside the name. A `~` marks a shortened name. On the dark theme, **Today** uses lime, **Week** blue, and **Month** violet. These colors follow the periods when you reorder them.

Press `Enter` for **Overview** or `2` for a larger **Trend** chart. Select an interval with `Up` or `Down`. Look for the underline and the `>` row with the date or time, tokens, and response count. A bar can combine several intervals when space is tight. You can still read each interval separately in the list.

## Keyboard and mouse controls

These shortcuts apply outside **Settings** and text fields.

| Task | Controls |
|---|---|
| Open **Overview** | `Enter` in the compact view, or `1` |
| Pin or unpin | `Space` opens and pins **Overview** from the compact view. In a detail view, `Space` or `Enter` toggles the pin. |
| Choose a view | `1` **Overview**, `2` **Trend**, `3` **Breakdown**, `4` **Settings**, `d` **Diagnostics**, `?` or `F1` **Help** |
| Cycle views | `Tab` and `Shift+Tab` cycle through **Overview**, **Trend**, **Breakdown**, and **Diagnostics**. |
| Change range | `Left` and `Right`, or `[` and `]`, change the trend range. In **Breakdown**, they switch between **Today**, **Week**, and **Month**. |
| Change interval | `g` cycles through automatic, hourly, daily, weekly, and monthly intervals. |
| Enter dates | Press `c`, enter a range such as `2026-05-01..2026-05-07`, then press `Enter`. Both dates count. |
| Select an interval or scroll | `Up` and `Down`, `k` and `j`, `PageUp` and `PageDown`, or `Home` and `End` |
| Change grouping | `b` cycles through model, provider, agent, and project. Agent groups distinguish parent and child activity. |
| Filter | `p` changes the provider and clears the model filter. `m` cycles through up to 100 recent models. |
| Clear filters | `0` shows all providers and models and resets the range, interval, period, and grouping. |
| Refresh | `r` checks for changes. `R` rereads the files, including previously scanned lines. |
| Return or quit | `Esc` returns to the compact view. `q` exits. |

Unpinned details collapse after 8 idle seconds by default. **Settings** and date entry stay open. If the terminal reports focus changes, the timer pauses while you use another window and starts over when you return.

On terminals that report mouse movement, move the pointer inside the compact frame to open **Overview**. You can also click inside the frame or use the wheel to scroll through details. Turn off hover expansion in **Settings** if you want to select terminal text. The terminal controls its own window frame, transparency, and always-on-top behavior.

### Trend ranges

The 24-hour range includes the current hour. In zones where the UTC offset changes between hour boundaries, the chart can show an extra interval. The 7-day and 30-day ranges include today. The 12-week and 12-month ranges include the current week and month respectively.

Custom ranges can span up to 3,660 days. For long ranges, TokTock can switch to larger intervals if hourly or daily values would produce too many rows.

## Change settings

Press `4` for **Settings**. Use `Tab`, `Shift+Tab`, `Up`, or `Down` to move between rows. Use `Left` and `Right` to choose a value or `Space` to toggle a switch.

Press `Enter` to edit text. Use `Ctrl+U` to clear the field, `Enter` to accept the value, or `Esc` to cancel the edit. Outside a field, press `s` to save or `Esc` to discard unsaved changes.

| Setting | Values |
|---|---|
| Time zone | An IANA name such as `Asia/Tokyo`, `America/New_York`, or `UTC`. Saving recalculates calendar boundaries. |
| Refresh interval | 2 to 3,600 seconds. The default is 15. |
| Collapse delay | 1 to 3,600 seconds. The default is 8. |
| Visible metrics | Use `Space` to show or hide a period or the share row. Reorder visible items with `Left` and `Right`. Keep at least one period visible. |
| Model limit | 1 to 50. The default is 5. |

You can also choose the starting view, grouping, provider, trend range, interval, and display units. Saving restores the configured defaults for the view's filters and range.

### Adjust the logo, colors, and layout

**Animate logo** follows **Color depth** in **Settings**. Press `Space` to switch motion off, then `s` to save. If you edit `config/config.toml` directly, set `animate_logo = false` in the existing `[ui]` section.

Animation is on by default. TokTock omits the key when it saves the default. If you go back to an older version, [remove this key first](docs/UPDATES.md#restore-the-previous-version).

In truecolor or 256-color mode, a blue-violet to cyan gradient drifts across the compact TT logo and the large TOKTOCK logo in **Overview**. Only the color and shading change. The artwork, values, charts, cursor, and mouse targets stay in place. Animation pauses when the logo is out of view or the terminal reports a loss of focus.

- Choose the dark, light, or monochrome theme for your terminal. **Color depth** defaults to automatic detection. If your terminal supports truecolor and shows too few colors, select truecolor explicitly.
- Use ASCII borders if lines or bars look uneven. This also switches the logo and bars to plain symbols. Use a font that covers the characters in your paths.
- Set `NO_COLOR` or select monochrome to suppress colors. The logo stays still in monochrome, ASCII, and 16-color modes, and on limited terminals.
- Try 76 columns by 5 rows for the compact view, or 70 columns by 23 rows for the full logo in **Overview**. In tight spaces, try 19 columns by 8 rows or 35 columns by 4 rows to see three totals.
- Narrow views shorten labels and can omit artwork or bars. TokTock can abbreviate numbers that exceed the selected units. If the totals still do not fit, enlarge the terminal or run `.\toktock.exe tui --once`.

See the [display guide](docs/DESIGN_SYSTEM.md) for more on layout and color.

## Choose log folders

TokTock searches the following folders and their subfolders by default.

| Provider | Windows default | Environment override |
|---|---|---|
| Codex CLI | `%USERPROFILE%\.codex\sessions` and its sibling `archived_sessions` if present | The same folders under `CODEX_HOME` |
| Claude Code | `%USERPROFILE%\.claude\projects` | `projects` under `CLAUDE_CONFIG_DIR` |

If logs are missing, press `4`. Select the option to add a folder for Codex or Claude Code. Enter the absolute path of the folder that holds the logs. You can add up to 32 folders per provider. Adding the first folder replaces automatic discovery for that provider.

To remove a path, open it with `Enter`, clear it with `Ctrl+U`, then press `Enter`. Remove all paths for a provider to restore automatic discovery. Press `s` to save. If a long path is cut off, press `Enter` to see the end. Use `Home` and `End` to inspect both ends, then `Esc` to leave it unchanged.

Use only your own local logs. Windows rejects UNC paths and network drives. Avoid links, junctions, and folders other people can write to. TokTock checks ownership before it reads a file. It skips files with another owner or an unverifiable owner. Check permission and read errors for logs owned by a group or administrator, or on a file system without ownership information.

### What a scan includes

TokTock reads newline-terminated records in `.jsonl` files. For Codex it also reads `.jsonl.zst` files. It waits for the final newline before it reads an unfinished record. It skips lines over 8 MiB and reports their count in **Diagnostics**. The decompression limit is 4 GiB per file.

The dashboard listens for file changes and checks every 15 seconds by default. Periodic checks continue if the terminal's environment cannot deliver file notifications.

Disabling a collector or removing a folder preserves earlier totals. Check **Diagnostics** or `collection.stats.retained_files` in `doctor --json` for files whose previous records still count. After a successful scan of a folder, TokTock drops records from deleted files. A response still counts if another file contains it. To count only current sources, see [rebuild the database](#rebuild-the-database).

## Storage and privacy

The default home is the folder containing `toktock.exe`, regardless of the working directory.

| Path relative to the home | Contents |
|---|---|
| `config/config.toml` | UTF-8 settings created at first launch, including any log paths you enter |
| `data/usage.sqlite3` | Usage, timestamps, model names, hashed identifiers, scan positions, and metadata for reconciliation |
| `logs/diagnostics.json` | Last scan status if diagnostic logging is enabled. Turning it off leaves the existing file in place. |
| `updates/` | Staged ZIP and executable backups for optional updates |

The database is unencrypted. TokTock has no fields for prompts, conversation text, tool output, or API keys. Names, paths, and usage patterns can still be sensitive. Keep the folder and backups private.

To select another home, run `.\toktock.exe --home "C:\TokTockData"`. Use that same `--home` with CLI queries, scans, and MCP. The database setting is a relative path inside the home, such as `data/second.sqlite3`. Changing the path leaves the original database in place. Use a `.sqlite3` filename outside `config`, `logs`, and `updates`.

## PowerShell commands

Run these commands from the extracted application folder.

| Command | Result |
|---|---|
| `.\toktock.exe` or `.\toktock.exe tui` | Open the dashboard and collect changes while it runs. |
| `.\toktock.exe tui --once` | Scan once and print a text snapshot. The dashboard also does this when standard input or output is redirected. |
| `.\toktock.exe config` | Open **Settings** and exit on save or cancel. This requires an interactive terminal. |
| `.\toktock.exe scan --json` | Scan changes and print JSON status. Add `--verify` to reread all records. |
| `.\toktock.exe doctor --json` | Check settings, detected folder counts, database integrity, and the last scan. A missing database stays uninitialized. |
| `.\toktock.exe summary` | Read stored totals for today, this week, and this month, weekly shares, and quality as JSON. No scan runs. |
| `.\toktock.exe sessions --limit 20` | List session keys and totals as JSON. The limit is 1 to 100. An optional `--provider` filters the list. |
| `.\toktock.exe mcp` | Start the [read-only MCP server](docs/MCP_CONTRACT.md) over standard input and output. |
| `.\toktock.exe update --help` | Show [update and rollback commands](docs/UPDATES.md). |
| `.\toktock.exe rebuild` | Scan into a new database, verify it, and switch the configured path on success. |

The following query selects May 1, 2026, its calendar week, and the whole month of May in Japan. The noon timestamp selects periods. It includes records later that afternoon.

```powershell
.\toktock.exe summary --provider codex --at "2026-05-01T12:00:00+09:00" --timezone Asia/Tokyo
```

Use `codex` or `claude_code` for `--provider`. The `summary` command also accepts `--model` and `--session-key`. Temporary dashboard filters do not carry over to CLI commands.

## Investigate missing or unexpected totals

1. Press `d` and check the last scan time, missing folders, read failures, unfinished lines, malformed records, and unsupported formats. Correct the folders or time zone in **Settings**, then press `r`.
2. Press `3` and review the quality counts in **Breakdown**. The table below explains the categories.
3. Run `.\toktock.exe doctor --json`. Under `collection`, `issues.excluded_tokens` counts cumulative differences with no identifiable response. `unallocated_tokens` counts usage held back as potential duplicates. Leave both amounts out of the total.
4. If a file was overwritten with the same size, modification time, and identity, an incremental scan can miss the change. Press `R` or run `.\toktock.exe scan --verify` to reread it.

| Quality | Meaning |
|---|---|
| `confirmed` | The recorded total agrees with its components. |
| `derived` | TokTock calculated usage from counters or components, or used the model specified for the turn. |
| `partial` | Some details are missing, such as the time or a token component. |
| `unknown` | TokTock could not classify the record. |

When a Codex response lacks a model name, TokTock checks the turn settings. **Breakdown** and **Diagnostics** show how often it used that fallback. The logs may omit a model change made by the service. Dated usage with no identifiable model still counts under the unknown model. See the [log format notes](docs/LOG_FORMAT_RESEARCH.md) for provider rules and limitations.

## Back up and recover

Close the dashboard, MCP clients, and scan commands before copying the entire home folder. Keep any SQLite `-wal` and `-shm` files with their database. Never move or delete them individually.

- For a configuration error, fix the indicated line in `config/config.toml`. If necessary, rename the file to keep a copy. Run `.\toktock.exe scan` to create defaults, then restore your custom log folders and database path.
- After an unexpected exit, run `.\toktock.exe doctor` followed by `.\toktock.exe scan`. TokTock commits scan positions and usage together for each file. It rereads unfinished work on the next scan.
- To migrate a supported older database, run `.\toktock.exe scan`. TokTock creates and checks a `toktock-v*.bak` backup beside the database before migration. It refuses to rewrite another application's database or a newer schema.

### Rebuild the database

If the database is damaged or you want to count only the current log folders, check that the source logs are available first. Missing folders and malformed lines can leave gaps in the rebuilt history.

Run `.\toktock.exe rebuild`. TokTock creates `data/rebuild-*/usage.sqlite3` and checks its integrity. Read errors or a lack of usable responses prevent the switch. The old database stays in place. You can restore its previous path in **Settings**.

### Restore a database after a migration

If an older version rejects a migrated database after `update rollback`, use the following steps.

1. Close the dashboard, MCP clients, and scan commands. Keep the current folder and migrated database intact.
2. Copy the migration backup named `toktock-v*.bak` to an unused path such as `data/recovered.sqlite3`. Leave the original backup and any nearby `-wal` and `-shm` files in place.
3. In `config/config.toml`, set `path = "data/recovered.sqlite3"` under `[storage]`. If you restored an older configuration, make the change in that copy. Check the [rollback instructions](docs/UPDATES.md#restore-the-previous-version) for incompatible settings.
4. Run `.\toktock.exe scan --verify` and then `.\toktock.exe doctor`. Check the counts and totals. Recovery of responses added after migration requires the original logs.

## Check the source

Earlier development builds used Rust 1.100.1. Run `cargo test --locked` in the source root for collection, aggregation, dashboard, MCP, and update tests. On Linux, `cargo build --release --locked` produces `target/release/toktock` for local checks. See the [Windows build and test record](docs/ACCEPTANCE.md) for platform coverage. Tests under Wine are separate from native Windows tests.

| Area | Source paths |
|---|---|
| Startup and settings | `src/main.rs`, `src/config.rs`, `config/config.example.toml` |
| JSONL parsing, duplicates, and gaps | `src/collectors/`, `src/scan/`, `src/domain.rs` |
| Database schema and migration | `src/schema.sql`, `src/db.rs` |
| Periods and breakdowns | `src/aggregate.rs`, `src/report.rs`, `src/dashboard.rs` |
| Dashboard, keys, and scan timing | `src/tui/` |
| MCP arguments and results | `src/mcp.rs` |
| Windows checks and updates | `src/windows.rs`, `src/update/` |
| Synthetic examples, tests, and packaging | `tests/`, `scripts/`, `packaging/windows/` |
