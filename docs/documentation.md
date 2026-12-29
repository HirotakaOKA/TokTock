# TokTock user guide

TokTock 0.4.1 is a portable app for Windows x64. It reads usage from local Codex CLI and Claude Code session logs. Normal scans work offline. The dashboard collects changes while it runs and catches up on the next launch.

## Start and exit

Follow the [first launch instructions](../README.md#start-on-windows) or [keep your existing settings and database](UPDATES.md#upgrade-from-an-offline-zip). Open PowerShell in the extracted folder and run `.\toktock.exe`. You can use Windows Terminal with a standard user account. Allow time for the first scan if you have many logs.

Press `q` to exit. If you are typing in a field, press `Esc` first.

## Read usage

The tabs are **Overview**, **Breakdown**, **Trend**, **Demand**, **Activity**, **Settings**, **Diagnostics**, and **Help**. Click a tab or use its printed shortcut. `Tab` and `Shift+Tab` move through the dashboard tabs. In the Settings editor, they move between fields. Open Settings with `4` or by clicking its tab. Left and Right still change the range on Overview, local Trend, and Breakdown.

The compact view shows token totals for three overlapping periods. The default time zone is `Asia/Tokyo`. **Today** starts at midnight, **Week** at midnight on Monday, and **Month** at midnight on the first. Settings can give each period its own start. Each period ends just before the next one starts. Adding the three totals would count some usage more than once.

The time in the upper right is the latest scan time. If you see `!` beside it, press `d` to check **Diagnostics**.

### How TokTock counts tokens

The total is uncached input plus cache reads, cache writes, and output. Codex includes cached tokens in input, so TokTock separates them before it adds the counts. Claude Code reports regular input, cache creation, and cache reads separately. Output already includes reasoning tokens.

TokTock reconciles Codex cumulative and incremental counts and checks for repeated Claude Code responses. Records without timestamps stay out of calendar totals. TokTock never substitutes a file's modification time. **Diagnostics** shows the number of undated responses and their token count.

Token counts up to 1,000,000 display as whole numbers by default. Larger counts use SI prefixes such as `1.25M` or `2.00G`. These figures describe recorded usage. They cannot determine charges or how much quota remains.

### Model shares and charts

**Overview**, the compact view opened with `Esc`, local **Trend** and **Breakdown** share one range and provider/model filter. The three comparison cards keep their calendar periods. Codex service windows, account history, lifetime usage and Activity have independent time scales. Windows **Menu → Compact** and **Overlay** show service limits only.

Use Left and Right for day, week, month or year. In Overview, Up and Down switch between Today/24h, Week/7d, Month/30d and Year/12m. Each pair remembers your choice until exit. At 14:35, the hourly 24h chart starts yesterday at 15:00 and includes the current partial hour. Calendar periods are the defaults.

Press `V` in Overview to switch between these two layouts without reloading. These excerpts use synthetic data.

```text
A   Today by model
    ▪ Atlas  ████······  400  40%     ▪ Iris  █·········  50  5%
    ▪ Birch  ███·······  300  30%
    ... stacked chart ...

B   ... stacked chart ...
    Today by model
    ▪ Atlas              400  40%     ▪ Iris              50  5%
    ▪ Birch              300  30%
```

The left column holds ranks 1–8 and the right holds 9–16. Narrow views use one column. **Other (rest)** combines later ranks. Squares match layers from bottom to top in range-wide rank order. Bar height measures total tokens. Narrow charts combine nearby intervals. In ASCII or monochrome, read the total bar and numeric shares. A `~` marks a shortened name.

In local **Trend**, select a time with Up or Down. Press `i` to inspect layer amounts, including layers too small to draw. Use arrows to scroll and `i` to return. In **Breakdown**, `b` changes grouping and `i` reveals the full selected name and count. The compact view shows up to three actual models. For shares of 40%, 30%, 15%, 10% and 5%, it shows 40%, 30% and 15%. Percentages use the entire filtered total.

## Check Codex limits

**Codex limits** starts off. To use it, sign in with ChatGPT in the official Codex CLI or the official Windows Codex app. For a standalone CLI, install it in a trusted location on `PATH`, choose ChatGPT in `codex login`, and confirm your sign-in with `codex login status`. TokTock uses the managed ChatGPT login for the built-in OpenAI provider. Token collection works without this setup. There is no Claude Code limit check.

Press `4`, select **Codex limits**, press `Space`, then `s`. This allows the official CLI to connect for account verification and quota checks. Turn the same switch off to stop checks. Use the same TokTock home in the dashboard, CLI and MCP.

Press `5` for **Demand**. Set independent **7d voluntary cap (%)** and **5h voluntary cap (%)** in Settings. A cap of 25% reserves 75% of the named window. The official maximum remains 100% for each window.

- Demand fixes each graph to the current reset cycle (7 days or 5 hours ending at reset). Weekly dates mark local midnight, with lighter lines at noon. The short graph labels local hours. Narrow views skip overlapping labels. Without a confirmed active cycle, the axis follows the available recent readings and projection. History retention still applies. The display can read up to 21,000 stored snapshots, independently of the forecast lookback.
- The two usage graphs preserve separate observation runs; missing readings and resets are never bridged. Windows Desktop draws the same generated model as antialiased native solid and dashed lines, while terminals retain the solid Braille lines. If native composition fails, Windows Desktop restores the same frame’s Braille output without retaining a partial drawing. The muted `|` marker spans all five graph rows at the current time and remains visible at intersections, while `│` is reserved for the percentage axis. Each projection uses the pace over **Demand lookback (min)** and continues to 100% or the next reset, whichever comes first. **Demand horizon (min)** sets an intermediate estimate shown beside the end reason when it precedes the endpoint and fits on screen. Both settings default to 360 minutes and accept 15 to 1,440 minutes.
- The Demand view shows the official reading and reset, elapsed time, budget to the cap, and conditional arrival times. `pp/h` means percentage points per hour. The short and medium lookbacks are up to 30 minutes and 3 hours for 5h, and 6 and 24 hours for 7d. Each needs observations at least one third of the requested span apart. The estimate uses the medium pace when supported and otherwise uses the short pace.
- The projection starts at the last official reading. The displayed unused budget and its average pace use the last observed usage and the time left now. The pace cut and demand index include the estimated time since that reading. A reported restriction, a reached voluntary cap, and a projected crossing have separate labels. Overview shows the main alerts without interrupting input.
- Enable **Adaptive forecast** to evaluate low, typical and high scenarios from the latest 28 days of comparable UTC weekday/hour observations and the live pace. Each future hour needs observations on at least three dates and an hour of total coverage. Any unsupported hour falls back to the basic forecast. The scenarios are conditional. A positive **Demand plan (min)** allocates each window’s voluntary budget to a continuous work block starting now. The plan reports caps separately and assesses only the portion before each confirmed reset.

Press `6` for **Activity**. The heatmap shows 364 local calendar days, with Monday-to-Sunday rows and weeks across columns; narrow terminals and Windows Desktop wrap whole weeks into additional blocks. Windows Desktop uses 10–14 DIP native squares with 2–3 DIP gaps independently of the font’s character width, while the terminal keeps the text-cell heatmap. Blank padding is outside the 364-day range, `□` is a day with no matching record, and `░` is a recorded zero. Positive days use `▂`, `▄`, `▆`, and `█`, selected at the unrounded 25%, 50%, and 75% boundaries of the interpolated P95 of positive days. The summary keeps recorded days separate from positive days and shows the actual peak value and date. `p` and `m` apply provider and model filters, and `o` cycles the database project identifiers; every change recalculates the heatmap, P95, thresholds, legend, and summary. This is local log coverage. The Codex account total has its own coverage on Overview. Press `1` or `2` to return.

Left/Right moves through the shared day, week, month, and year range pairs in **Overview**, **Trend**, and **Breakdown**. Each pair remembers whether its calendar or rolling range was last selected. Trend shows the selected range, date bounds, effective interval and filter. Trend and Breakdown highlight the current range at the top.


- **Codex 7d** shows the percentage **used** in the official seven-day window. At 0% the track is empty. At 100% it is full. A narrow terminal can show a shorter bar or just the number. The meter is independent of **Week**, log folders, model and provider filters.
- Open **Overview** with `Enter` or hover. **Read** shows the last successful capture. **Reset** and the countdown come from the time Codex supplied. Times use the time zone in **Settings**, initially `Asia/Tokyo`. Use **Show 7d limit** and **Show 5h limit** to control which windows appear in Overview and compact views. Demand and online reads still use the available windows.
- When Codex reports usage for only one window, the other shows **UNKNOWN** in the Overview and Demand details if that row is visible.
- A single `!` or double `!!` next to a percentage marks your warning or critical threshold. Only Codex can say whether ordinary usage is allowed or a limit was reached. Neither the color nor the countdown determines that.
- The dashboard checks on startup, every five minutes and after change notifications. Press `l` (lowercase L) to refresh. Closing details keeps checks running. The countdown changes locally without contacting Codex.
- To refresh without opening the dashboard, run `.\toktock.exe quota --refresh`. To read the last verified result, run `.\toktock.exe quota`. Both honor the switch. The [read-only MCP tool](MCP_CONTRACT.md#codex-quota) also works with the dashboard closed.

### When a limit is missing or stale

| Display | What to do |
|---|---|
| `-- OFF` | Enable **Codex limits** if you want online checks. |
| `-- ...` | A read is in progress. |
| `-- UNKNOWN` | Open **Overview** or **Diagnostics**. A missing value is never counted as 0%. A plan may have only a shorter limit, a different window or no limits to report. |
| `STALE` | The last verified value may be out of date. Refresh and check **Read**. A failed usage read, a future capture time, a passed reset or three refresh intervals without a successful check can trigger this state. |
| `due` | The reset time has passed. TokTock keeps the prior percentage until Codex provides a new one. |

TokTock hides stored readings when it cannot verify the current user and workspace, including after a logout or connection loss. It retries after failures with increasing delays. If another process changes the login or profile, restart the dashboard and connected MCP clients. The official CLI can cache a login and some credential stores do not signal changes.

TokTock needs a Codex CLI that supplies the active user and workspace. On Windows, if the CLI is missing from `PATH` or its initial account response uses an older format, TokTock tries the CLI included with the official Codex app registered for the current Windows user. This also applies when you open `toktock.exe` directly. If Diagnostics still asks for a newer CLI, update the official Codex app or put a current standalone CLI first on `PATH`. Supported standalone layouts include the Windows x64 npm package. TokTock skips relative paths, the current directory and the portable folder. A quota reply may omit its account ID. TokTock saves its figures only after verifying which user and workspace the reply belongs to. See [protocol details](LOG_FORMAT_RESEARCH.md#codex-account-limits-investigated-for-020).

## Read Codex account usage

In **Settings** (`4`), turn on **Codex account usage** with `Space`, then save with `s`. The switch starts off and uses the same managed ChatGPT login as **Codex limits**. Account usage was verified with Codex CLI 0.179.0. The lifetime token count and latest daily bucket appear at the bottom of **Overview** (`1`). For all reported days, open **Trend** (`2`), press `a` for App Server usage, and use `Up` and `Down` to select a date. Press `l` or run `.\toktock.exe quota --refresh` to refresh. The [read-only MCP tool](MCP_CONTRACT.md#codex-account-usage) returns the latest saved reading.

These values come from the official App Server and use the service's counting rules. TokTock keeps the supplied dates and records missing values as unknown. The inclusion of CLI, Cloud and regular ChatGPT activity is unverified. **Today**, **Week**, **Month** and other local-log totals continue to use only local records. [App Server token usage](https://learn.chatgpt.com/docs/app-server#7-token-usage-chatgpt)

## Keyboard and mouse controls

These shortcuts apply outside **Settings** and text fields.

| Task | Controls |
|---|---|
| Open **Overview** | `Enter` in the compact view, or `1` |
| Pin or unpin | `Space` opens and pins **Overview** from the compact view. In a detail view, `Space` or `Enter` toggles the pin. |
| Choose a view | `1` **Overview**, `2` **Trend**, `3` **Breakdown**, `4` **Settings**, `5` **Demand**, `6` **Activity**, `d` **Diagnostics**, `?` or `F1` **Help** |
| Cycle views | `Tab` and `Shift+Tab` cycle through **Overview**, **Trend**, **Breakdown**, **Demand**, and **Diagnostics**. |
| Change range | `Left` and `Right`, or `[` and `]`, move through the shared day, week, month, and year range pairs in **Overview**, **Trend**, and **Breakdown**. In **Overview**, `Up` and `Down` switch between the two ranges in the current pair. |
| Change interval | `g` cycles through automatic, hourly, daily, weekly, and monthly intervals. |
| Enter dates | Press `c`, enter a range such as `2026-05-01..2026-05-07`, then press `Enter`. Both dates count. |
| Select or scroll | In **Overview**, `Up` and `Down` switch ranges; `k` and `j`, `PageUp` and `PageDown`, or `Home` and `End` scroll. In **Trend**, `Up` and `Down` select a time interval. In **Breakdown**, they move through the rows. |
| Change grouping | `b` cycles through model, provider, agent, and project. Agent groups distinguish parent and child activity. |
| Filter | `p` changes the provider and clears the model filter. `m` cycles through up to 100 recent models. |
| Clear filters | `0` shows all providers and models and resets the range, interval, period, and grouping. |
| Refresh Codex readings | `l` refreshes the enabled Codex limits and account usage. |
| Refresh logs | `r` checks for changes. `R` rereads the files, including previously scanned lines. |
| Return or quit | `Esc` returns to the compact view. `q` exits. |

Overview stays expanded by default. Turn on **Auto compact** to collapse unpinned details after the configured delay, initially 8 seconds. **Settings** and date entry stay open. If the terminal reports focus changes, the timer pauses while you use another window and starts over when you return.

On terminals that report mouse movement, move the pointer inside the compact frame to open **Overview**. You can also click inside the frame or use the wheel to scroll through details. Turn off hover expansion in **Settings** if you want to select terminal text. The terminal controls its own window frame, transparency, and always-on-top behavior.

### Trend ranges

**Today**, **Week**, **Month**, and **Year** use their configured local calendar starts. **24h** covers 24 hourly buckets including the current hour. A daylight-saving transition can skip or repeat a local clock label without adding an interval. **7d** and **30d** include today. **12m** includes the current month. The older **12w** setting remains readable but is not part of the normal range cycle.

Custom ranges can span up to 3,660 days. For long ranges, TokTock can switch to larger intervals if hourly or daily values would produce too many rows.

## Change settings

Press `4` for **Settings**. The editor shows the active group at the top: General, Visual, Advanced, or Other. Use `Tab`, `Shift+Tab`, `Up`, or `Down` to move between rows. Use `Left` and `Right` to choose a value or `Space` to toggle a switch.

Press `Enter` to edit text. Use `Ctrl+U` to clear the field, `Enter` to accept the value, or `Esc` to cancel the edit. Outside a field, press `s` to save or `Esc` to discard unsaved changes.

| Setting | Values |
|---|---|
| Time zone | An IANA name such as `Asia/Tokyo`, `America/New_York`, or `UTC`. Saving recalculates calendar boundaries. |
| Refresh interval | 2 to 3,600 seconds. The default is 15. |
| Collapse delay | 1 to 3,600 seconds. The default is 8. |
| Visible metrics | Use `Space` to show or hide a period or the share row. Reorder visible items with `Left` and `Right`. Keep at least one period visible. |
| Codex limits | Off by default. This switch is separate from collecting local Codex logs. |
| Codex account usage | Off by default. Reads account token usage independently of Codex limits and local logs. |
| Quota refresh (s) | 30 to 3,600 seconds. The default is 300. |
| Quota history (d) | 1 to 3,650 days. The default is 30. A successful save removes old readings in the relevant cache. The account usage cache keeps the latest reading for each verified user and workspace. |
| Quota warning (%) and Quota critical (%) | Whole percentages from 1 to 100, with warning below critical. The defaults are 70 and 90. |
| Breakdown model limit | 1 to 50. The default is 5. |

You can also choose the starting view, grouping, provider, trend range, interval, and display units. Changes to display preferences keep the current filters and range.

Token display defaults to SI prefixes above 1,000,000. Choose `scientific` for exponent notation or `exact` for full counts. The `decimal_places` setting controls precision from 0 to 6, with a default of 2. Existing `auto` settings use SI formatting. The `k` and `m` settings retain their previous behavior. Stored values and MCP responses remain unchanged.

The old `extra_idle_emoji` and `scan_emoji` fields are ignored. Remove them when editing old configurations.

Each calendar start is independent. Edit the existing `[general]` section. The defaults are `day_start = "00:00"`, `week_start = "Mon 00:00"`, `month_start = "01 00:00"` and `year_start = "01-01 00:00"`. Use whole hours in the configured time zone. Missing dates use the last day of that month.

If you edit `config/config.toml` directly, the optional section below shows the defaults. Edit an existing section in place. The dashboard omits this section when all values match the defaults.

```toml
[quota]
enabled = false
account_usage = false
refresh_interval_seconds = 300
history_days = 30
warning_percent = 70
critical_percent = 90
```

### Adjust the logo, colors, and layout

On the first **Overview** visit, the large wordmark pulses and holds for three seconds when it fits. It fades in place, then the data moves up once. In the compact view the violet T grows and recedes, followed by the cyan T, and both return to their resting size.

Press `4` and move to the logo settings below **Color depth**. Use `Space` to toggle a switch, `Enter` to edit a value, and `s` to save.

| Setting | Default | Effect |
|---|---|---|
| **Animate logo** | On | Turn it off to keep both logos still. |
| **Reduce motion** | Off | Keep both logos still while retaining your other motion preferences. |
| **Play on startup** | On | Turn it off to skip the opening pulse. Switching into either view still plays it. |
| **Loop logo** | Off | Repeat the effect while the full logo is visible. |
| **Animate unfocused** | Off | Let the visible logo animate when the window loses focus. |
| **Logo period (ms)** | Auto | Set the time between starts when looping. Auto starts the next pulse as soon as the current one ends. |
| **Logo duration (ms)** | Auto | Set the length of a full pulse to at least 100 ms. Auto uses the timing for each logo. |
| **Logo jitter (%)** | 0 | Vary the wait and strength once per pulse, from 0 to 100%. |

The period must cover a full pulse in both views. For example, a 5,000 ms period and a 1,500 ms duration give a 3,500 ms wait. At 20% jitter, the wait varies from 2,800 to 4,200 ms and the strength varies independently from 80 to 100% of the configured strength. Every pulse still lasts 1,500 ms.

An ordinary scan or quota update will never restart a finished pulse. A resize interrupts it. By default, losing focus also interrupts it on terminals that report focus. In loop mode, animation can resume once the logo fits and the window has focus or **Animate unfocused** is on.

To turn animation off in `config/config.toml`, set `animate_logo = false` under the existing `[ui]` heading. The [display guide](DESIGN_SYSTEM.md#the-two-logos) covers timing and advanced controls. Check the [rollback instructions](UPDATES.md#restore-the-previous-version) before using custom settings with an older executable.

- Choose the dark, light, or monochrome theme for your terminal. **Color depth** defaults to automatic detection. If your terminal supports truecolor and shows too few colors, select truecolor explicitly.
- Use ASCII borders if lines or bars look uneven. This also switches the logo and bars to plain symbols. Use a font that covers the characters in your paths.
- Set `NO_COLOR` or select monochrome to suppress colors. The logo stays still in monochrome, ASCII, and 16-color modes, and on limited terminals.
- Try 76 columns by 5 rows for the compact view, or 70 columns by 23 rows for the full logo in **Overview**. In tight spaces, try 19 columns by 8 rows or 35 columns by 4 rows to see three totals.
- Narrow views shorten labels and can omit artwork or bars. TokTock can abbreviate numbers that exceed the selected units. If the totals still do not fit, enlarge the terminal or run `.\toktock.exe tui --once`.

See the [display guide](DESIGN_SYSTEM.md) for more on layout and color.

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
| `data/codex-quota.sqlite` | Official quota readings by hashed account and workspace, independent of the token database. Disabling checks keeps the file. |
| `data/codex-account-usage.sqlite` | Latest account token summary and daily buckets by hashed user and workspace. Disabling account usage keeps the file. |
| `logs/diagnostics.json` | Last scan status if diagnostic logging is enabled. Turning it off leaves the existing file in place. |
| `updates/` | Staged ZIP and executable backups for optional updates |

Both databases are unencrypted. Quota history omits email, raw account IDs, authentication data and raw messages. The pseudonymous key links readings for the same user and workspace. TokTock has no fields for prompts, conversation text, tool output, or API keys. Names, paths, and usage patterns can still be sensitive. Keep the folder and backups private.

To select another home, run `.\toktock.exe --home "C:\TokTockData"`. Use that same `--home` with CLI queries, scans, and MCP. The database setting is a relative path inside the home, such as `data/second.sqlite3`. Changing the path leaves the original database in place. Use a `.sqlite3` filename outside `config`, `logs`, and `updates`.

## PowerShell commands

Run these commands from the extracted application folder.

| Command | Result |
|---|---|
| `.\toktock.exe` or `.\toktock.exe desktop` | Open the standalone Windows dashboard. |
| `.\toktock.exe tui` | Open the terminal dashboard and collect changes while it runs. |
| `.\toktock.exe tui --once` | Scan once and print a text snapshot. The `tui` command also does this when standard input or output is redirected. |
| `.\toktock.exe config` | Open **Settings** and exit on save or cancel. This requires an interactive terminal. |
| `.\toktock.exe scan --json` | Scan changes and print JSON status. Add `--verify` to reread all records. |
| `.\toktock.exe doctor --json` | Check settings, detected folder counts, database integrity, and the last scan. A missing database stays uninitialized. |
| `.\toktock.exe summary` | Read stored totals for today, this week, and this month, weekly shares, and quality as JSON. No scan runs. |
| `.\toktock.exe sessions --limit 20` | List session keys and totals as JSON. The limit is 1 to 100. An optional `--provider` filters the list. |
| `.\toktock.exe quota` | Read cached limits as JSON. Add `--refresh` to refresh the Codex readings enabled in Settings. With both switches off, the command works offline. |
| `.\toktock.exe mcp` | Start the [read-only MCP server](MCP_CONTRACT.md) over standard input and output. |
| `.\toktock.exe update --help` | Show [update and rollback commands](UPDATES.md). |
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

When a Codex response lacks a model name, TokTock checks the turn settings. **Breakdown** and **Diagnostics** show how often it used that fallback. The logs may omit a model change made by the service. Dated usage with no identifiable model still counts under the unknown model. See the [log format notes](LOG_FORMAT_RESEARCH.md) for provider rules and limitations.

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
3. In `config/config.toml`, set `path = "data/recovered.sqlite3"` under `[storage]`. If you restored an older configuration, make the change in that copy. Check the [rollback instructions](UPDATES.md#restore-the-previous-version) for incompatible settings.
4. Run `.\toktock.exe scan --verify` and then `.\toktock.exe doctor`. Check the counts and totals. Recovery of responses added after migration requires the original logs.

## Check the source

Earlier development builds used Rust 1.100.1. Run `cargo test --locked` in the source root for collection, aggregation, dashboard, MCP, and update tests. On Linux, `cargo build --release --locked` produces `target/release/toktock` for local checks. See the [Windows build and test record](ACCEPTANCE.md) for platform coverage. Tests under Wine are separate from native Windows tests.

| Area | Source paths |
|---|---|
| Startup and settings | `src/main.rs`, `src/config.rs`, `config/config.example.toml` |
| JSONL parsing, duplicates, and gaps | `src/collectors/`, `src/scan/`, `src/domain.rs` |
| Codex account checks, limits, history and display | `src/quota/`, `src/tui/render/limits.rs` |
| Database schema and migration | `src/schema.sql`, `src/db.rs` |
| Periods and breakdowns | `src/aggregate.rs`, `src/report.rs`, `src/dashboard.rs` |
| Dashboard, keys, and scan timing | `src/tui/` |
| MCP arguments and results | `src/mcp.rs` |
| Windows checks and updates | `src/windows.rs`, `src/update/` |
| Synthetic examples, tests, and packaging | `tests/`, `scripts/`, `packaging/windows/` |

## Open a standalone window on Windows

From the extracted folder, open `toktock.exe` to launch the Windows desktop dashboard. A shortcut can omit arguments or keep the explicit `desktop` argument. The desktop command detaches from its launch console. Use `.\toktock.exe tui` for the terminal version, and `.\toktock.exe mcp` for the existing stdio server. All three use the same portable settings and data.

- **F6** or the title bar **Menu** opens window options. Drag the title bar to move and drag an edge to resize. Lock position and size to keep the window in place.
- **F7** selects Standard. It uses the existing dashboard, views, keyboard controls, and logo motion. **F8** selects Compact. Its options control which quota countdown, pace, prediction, and alert lines appear beside the separate weekly and five-hour readings. Enable Codex limits in Standard Settings to see readings.
- In Standard, `Esc` selects the compact view and shrinks the window. `Enter` restores Overview. Use the mouse wheel to read rows that extend below the window.
- **F9** selects Overlay. It stays above standard windows. Toggle click-through or non-activating clicks independently. Click-through ignores all pointer input. Non-activating clicks keep the current application's keyboard focus.
- **Ctrl+Alt+F9** hides or shows the window. **Ctrl+Alt+F10** restores input in Overlay or puts it back into click-through mode. If either shortcut is unavailable, the options that could make the window unreachable stay disabled. TokTock registers those two shortcuts with Windows and does not monitor other applications' keystrokes.
- Adjust the font size from **Menu**, or choose **Opacity…** for live whole-window, background, and text/graph sliders. Use `Tab` and the arrow keys to adjust a slider with the keyboard. Set **Background** to `0%` for a clear background. Changes apply to the current window mode. **Clear** is the default. **Glass (experimental)** asks Windows to blur the background. Support varies with the compositor and transparency settings. If unavailable, check the reason shown with Clear. A successful request does not guarantee visible blur. The mode and time zone appear together in the title bar.
- The desktop window saves geometry and options for each mode in `config/desktop.toml` and restores the last mode. It moves an off-screen window into a connected monitor's work area. Leave this file in place to keep your choices. The terminal does not depend on this file.

One desktop window can use a portable folder at a time. Token collection, quota readings, updates, and MCP continue to follow the existing offline and opt-in rules.
