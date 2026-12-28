# TokTock

<!-- github-preview:start -->
![TokTock Overview with daily, weekly and monthly token totals, Codex limits, a daily trend and model shares](docs/images/toktock-overview.png)

*TokTock 0.2.1 Overview in a Linux terminal with synthetic local logs and a mock Codex App Server.*
<!-- github-preview:end -->

TokTock shows how many tokens Codex CLI and Claude Code used on this PC. The compact dashboard shows **Today**, **Week**, and **Month** together, with the selected range's top three models below. Press `Enter` to see the trend and cache breakdown.

**TokTock is portable on Windows x64.** Press `5` for Codex demand forecasts and `6` for local token activity. Codex limits use your existing Codex CLI. No Codex executable or credentials come with the ZIP.

If you use an earlier version, follow the [offline upgrade steps](docs/UPDATES.md#upgrade-from-an-offline-zip) to keep your settings and database.

## Start on Windows

You can run TokTock without administrator rights or a separate runtime. When a release is available, download the portable ZIP and its checksum from [GitHub Releases](https://github.com/HirotakaOKA/TokTock/releases).

1. In PowerShell, run `Get-FileHash .\TokTock-Windows-x64.zip -Algorithm SHA256` in the download folder.
2. Compare the hash with the first value in the accompanying `.sha256` file from your trusted source. **If the values differ, leave the ZIP closed.**
3. Extract the ZIP into a local folder that only you can write to. Avoid `Program Files` and shared folders.
4. Open PowerShell in the extracted `TokTock-Windows-x64` folder and run the command below.

```powershell
.\toktock.exe
```

On first launch, TokTock creates `config` and `data` beside the executable. It scans existing logs under `.codex\sessions` and `.claude\projects` in your user profile. The first scan can take time. Later scans process changes. While open, the dashboard watches for file changes and checks every 15 seconds by default.

Use `.\toktock.exe desktop` for the standalone Windows window. The desktop shares the existing dashboard and settings and adds compact and overlay modes. See [desktop controls](docs/documentation.md#open-a-standalone-window-on-windows).

## Read the dashboard

Try 76 columns by 5 rows for the compact view. The bar segments follow the same order as the model names. Read the percentages for shares too small to fill a cell. In **Overview**, use Left and Right for day, week, month or year. Up and Down switch between calendar and rolling periods. Press `V` to move model names below the stacked chart. The opening wordmark fades in place.

| Task | Keys |
|---|---|
| Open **Overview** | Press `Enter` or `1`. You can also move the pointer inside the compact frame if your terminal reports mouse movement. |
| Keep details open | Overview stays expanded by default. To enable idle collapse, turn on **Auto compact** in Settings. Press `Space` to pin or unpin. |
| Inspect usage | Press `2` for **Trend** or `3` for **Breakdown**. Press `b` to group by model, provider, agent, or project. |
| Change log folders or time zone | Press `4` for **Settings** and `s` to save. The default zone is `Asia/Tokyo`. Weeks start on Monday and months on the first. |
| Investigate a scan warning | Press `d` for **Diagnostics** when you see `!` next to the scan time. Check for missing logs or a late scan. Press `r` to scan again. |
| Get help or quit | Press `?` for **Help**, `Esc` to go back, or `q` to quit. |

To stop logo motion, press `4`, turn on **Reduce motion** with `Space` and press `s`. ASCII, monochrome, 16-color modes and `NO_COLOR` skip the opening animation. See [logo settings](docs/documentation.md#adjust-the-logo-colors-and-layout) for startup and looping options.

For a light terminal, select the light theme in **Settings**. If the borders look uneven, choose ASCII borders. To print one snapshot, run `.\toktock.exe tui --once`.

## Check your Codex limit

1. Use `codex login status` to check your ChatGPT sign-in. Use the built-in OpenAI provider. Keep your Codex CLI installation on `PATH`.
2. Press `4`, select **Codex limits**, press `Space` to turn it on and `s` to save. **This allows online checks.** Leave it off for offline use.
3. Read **Codex 7d** in the top border. At 68% used, the bar fills 17 of 25 cells. **Week** still counts tokens since Monday. Only Codex sets the reset time.
4. Press `Enter` to see the last reading, local reset times, countdowns and the five-hour limit when available. Press `l` (lowercase L) to refresh. Closing details keeps checks running every five minutes by default.

`--` means there is no verified percentage. A `STALE` reading needs a fresh check. See [how to check your limits](docs/documentation.md#check-codex-limits) for sign-in requirements, failure states and settings.

## Understand the numbers and protect your data

- Totals reflect local records. They do not determine your bill or your limits. The Codex meter uses the official account response. Responses without a time appear in **Diagnostics** and stay out of calendar totals.
- When a Codex response omits the model, TokTock checks the turn settings. Press `3` to see how often it did so. Usage with an unknown model still counts.
- TokTock stores usage, times, and model names in an unencrypted SQLite database. Settings can include paths you entered. It keeps conversation text and tool output out of the database. Keep the application folder private.
- Normal collection works offline. The optional [read-only MCP server](docs/MCP_CONTRACT.md) shares results with registered clients. A client can forward them to an external model.
- [Automatic update downloads](docs/UPDATES.md) are off by default. They use GitHub CLI to read releases in `HirotakaOKA/TokTock`. TokTock stages a verified ZIP for you to install manually.

## Test results for 0.2.1

We used 100 synthetic sessions and 1,000 responses in Codex Cloud. The dashboard played the default opening pulse in truecolor, scanned every 15 seconds and kept online checks off.

| Measurement | Linux x64 | Windows x64 under Wine 10 |
|---|---:|---:|
| Median startup, 11 launches | 36.26 ms | 522.40 ms |
| Median screen change, 44 key presses | 0.81 ms | 10.33 ms |
| Average CPU, 120 seconds idle | 0.083% of one core | 0.025% of one core |
| Peak memory sample | 9.05 MiB RSS | 23.71 MiB working set |

Under Wine the first switch to **Overview** took 273 ms. It was the only switch above 100 ms. Both resting logos matched the previous version. With regular scans delayed and the pulses over, neither view sent any terminal output in a 25-second Linux sample. See the [test record](docs/ACCEPTANCE.md) and [performance notes](docs/PERFORMANCE.md).

The 0.2.0 tests verified the official Codex CLI handshake while signed out. We have not verified the numbers against a signed-in account, your logs, native Windows or Windows Terminal.

## Release builds

Each stable release supplies `TokTock-Windows-x64.zip` with `toktock.exe` and a matching `TokTock-Windows-x64.zip.sha256`. The assets come from the successful Windows build for the version tag on protected `main`. See the [release procedure](docs/UPDATES.md#publish-a-windows-release).

## More guides

- The [user guide](docs/documentation.md) covers keys, display options, log folders, filters, commands, backups, and recovery.
- The [log format notes](docs/LOG_FORMAT_RESEARCH.md) explain Codex counters, Claude Code duplicates, and cache usage.
- The [display guide](docs/DESIGN_SYSTEM.md) covers colors and motion. The [architecture notes](docs/ARCHITECTURE.md) describe storage and aggregation.
- The [build and test instructions](docs/ACCEPTANCE.md) cover checks you can run from source.
- In the source checkout, see `.dagu/README.md` for Dagu tasks, independent reviews, and Windows checks.
