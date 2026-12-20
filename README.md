# TokTock

TokTock shows how many tokens Codex CLI and Claude Code used on this PC. The compact dashboard shows **Today**, **Week**, and **Month** together, with this week's model shares below. Press `Enter` to see the trend and cache breakdown.

**Version 0.2.0 is a portable preview for Windows x64.** It adds an optional meter for the seven-day Codex limit. You can keep the dashboard offline or connect through your existing Codex CLI. No Codex executable or credentials come with the ZIP.

If you use 0.1.2 or an earlier version, follow the [offline upgrade steps](docs/UPDATES.md#upgrade-from-an-offline-zip) to keep your settings and database.

## Start on Windows

You can run TokTock without administrator rights or a separate runtime.

1. In PowerShell, run `Get-FileHash .\TokTock-0.2.0-Windows-x64.zip -Algorithm SHA256` in the download folder.
2. Compare the hash with the first value in the accompanying `.sha256` file from your trusted source. **If the values differ, leave the ZIP closed.**
3. Extract the ZIP into a local folder that only you can write to. Avoid `Program Files` and shared folders.
4. Open PowerShell in the extracted `TokTock-Windows-x64` folder and run the command below.

```powershell
.\toktock.exe
```

On first launch, TokTock creates `config` and `data` beside the executable. It scans existing logs under `.codex\sessions` and `.claude\projects` in your user profile. The first scan can take time. Later scans process changes. While open, the dashboard watches for file changes and checks every 15 seconds by default.

## Read the dashboard

Try 76 columns by 5 rows for the compact view. The bar segments follow the same order as the model names. Read the percentages for shares too small to fill a cell. At 70 columns by 23 rows or larger, **Overview** has room for the full TOKTOCK logo.

| Task | Keys |
|---|---|
| Open **Overview** | Press `Enter` or `1`. You can also move the pointer inside the compact frame if your terminal reports mouse movement. |
| Keep details open | Press `Space` to pin or unpin. Unpinned details collapse after 8 seconds of inactivity by default. |
| Inspect usage | Press `2` for **Trend** or `3` for **Breakdown**. Press `b` to group by model, provider, agent, or project. |
| Change log folders or time zone | Press `4` for **Settings** and `s` to save. The default zone is `Asia/Tokyo`. Weeks start on Monday and months on the first. |
| Investigate a scan warning | Press `d` for **Diagnostics** when you see `!` next to the scan time. Check for missing logs or a late scan. Press `r` to scan again. |
| Get help or quit | Press `?` for **Help**, `Esc` to go back, or `q` to quit. |

To stop the animation, press `4` and select **Animate logo** just below **Color depth**. Press `Space` to turn it off, then `s` to save. The logo also stays still in ASCII, monochrome, and 16-color modes, or when `NO_COLOR` is set.

For a light terminal, select the light theme in **Settings**. If the borders look uneven, choose ASCII borders. To print one snapshot, run `.\toktock.exe tui --once`.

## Check your Codex limit

1. Use `codex login status` to check your ChatGPT sign-in. Use the built-in OpenAI provider. Keep your Codex CLI installation on `PATH`.
2. Press `4`, select **Codex limits** just below **Shares**, press `Space` to turn it on and `s` to save. **This allows online checks.** Leave it off for offline use.
3. Read **Codex 7d** in the top border. At 68% used, the bar fills 17 of 25 cells. **Week** still counts tokens since Monday. Only Codex sets the reset time.
4. Press `Enter` to see the last reading, local reset times, countdowns and the five-hour limit when available. Press `l` (lowercase L) to refresh. Closing details keeps checks running every five minutes by default.

`--` means there is no verified percentage. A `STALE` reading needs a fresh check. See [how to check your limits](documentation.md#check-codex-limits) for sign-in requirements, failure states and settings.

## Understand the numbers and protect your data

- Totals reflect local records. They do not determine your bill or your limits. The Codex meter uses the official account response. Responses without a time appear in **Diagnostics** and stay out of calendar totals.
- When a Codex response omits the model, TokTock checks the turn settings. Press `3` to see how often it did so. Usage with an unknown model still counts.
- TokTock stores usage, times, and model names in an unencrypted SQLite database. Settings can include paths you entered. It keeps conversation text and tool output out of the database. Keep the application folder private.
- Normal collection works offline. The optional [read-only MCP server](docs/MCP_CONTRACT.md) shares results with registered clients. A client can forward them to an external model.
- [Automatic update downloads](docs/UPDATES.md) are off by default. They require GitHub CLI access to private releases in `HirotakaOKA/TokTock`. TokTock stages a verified ZIP for you to install manually.

## Test results for 0.2.0

With online checks off, we measured the compact dashboard using 100 synthetic sessions and 1,000 responses in Codex Cloud. The logo was moving in truecolor.

| Measurement | Linux x64 | Windows x64 under Wine 10 |
|---|---:|---:|
| Median startup, 11 launches | 37.58 ms | 581.46 ms |
| Median screen change, 44 key presses | 0.85 ms | 9.93 ms |
| Average CPU, 120 seconds idle | 0.57% of one core | 0.14% of one core |
| Peak memory sample | 8.88 MiB RSS | 23.84 MiB working set |

The first switch to **Overview** under Wine took 292 ms. It was the only switch over the 100 ms target. With quota checks enabled against a mock server, each dashboard reused one child and kept one copy of an unchanged snapshot. The [test record](docs/ACCEPTANCE.md) and [performance notes](docs/PERFORMANCE.md) explain the setup.

We verified the official Codex CLI handshake while signed out. We have not verified the numbers against a signed-in account, your logs, native Windows or Windows Terminal.

## More guides

- The [user guide](documentation.md) covers keys, display options, log folders, filters, commands, backups, and recovery.
- The [log format notes](docs/LOG_FORMAT_RESEARCH.md) explain Codex counters, Claude Code duplicates, and cache usage.
- The [display guide](docs/DESIGN_SYSTEM.md) covers colors and motion. The [architecture notes](docs/ARCHITECTURE.md) describe storage and aggregation.
- The [build and test instructions](docs/ACCEPTANCE.md) cover checks you can run from source.
