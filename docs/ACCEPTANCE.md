# TokTock acceptance tests

## Version 0.2.1

This release changes logo motion, display preferences and related tests and guides. The baseline is 0.2.0 at `75ba332f6b6bd612010f1c1c88dcb782d711c85d`. We tested the Linux x64 release directly in Codex Cloud on 2026-12-20 UTC. The extracted Windows x64 GNU executable ran under Wine 10. All sessions and account readings were synthetic.

### Motion checks

| Requirement | Result |
|---|---|
| 1. Shared drawing | The two original masks, half blocks, palette and shadow form the input to one transform. A unit test compared each unscaled raster with the original cell encoder. |
| 2. Return to rest | The first and last cells matched the 0.2.0 static executable for both logos, both themes and both color depths. All eight pairs matched on Linux and again under Wine. |
| 3. Compact depth | A dark truecolor Linux run produced 18 states including the return to rest. Expansion centered on 206 and 346 ms. Recession peaked at 417 and 584 ms. The two shadow profiles followed in order. The first T never rotates. |
| 4. Overview wave | The same test read 32 states. Outward movement centered on 235, 325, 419, 508, 599, 687 and 777 ms. Inward movement and the shadows progressed across all seven letters in order. |
| 5. Layout | The live test compared the cells outside the patch on each update, excluding the status row. It exercised 60 × 5, 70 × 23, 71 × 25 and 97 × 27 with extreme settings at 20 or 30 fps. Narrow windows hid the mark. Unit tests checked the meter target, resize during motion and repaint during a pulse. |
| 6. Shape and shading | In addition to comparing cells at rest, the test measured new coverage in an empty column, loss of coverage on the original stroke and changes in the spatial distribution of shadow colors. It checked each letter in truecolor and 256 colors on both backgrounds. |
| 7. Motion preferences | The original off switch, nested off switch, reduced motion with loop on, zero scale, static renderer, ASCII, monochrome, 16 colors, `NO_COLOR` and `TERM=dumb` all stopped animation. Live edits took effect. |
| 8. Deadlines | Late frames matched punctual draws at the same elapsed time. The final tick dropped the deadline. The default sent zero bytes during each of two isolated 25-second idle samples. Focus loss, hidden marks and the other screens stopped the loop. |
| 9. Portability | The Linux and Windows Rust suites passed 141 tests each. We exercised Windows console output, real key input and motion settings under Wine. Native Windows, Windows Terminal, physical pointer reporting and native resize events remain unverified. |

We compared the Linux pseudoterminal output at 76 × 5 and 84 × 26 against a build of the previous commit with `animate_logo = false`. The separate still sheet uses live cells from a run with the quota fixture. It shows two complete resting views and eleven timed crops. The test checked every logo half-cell in those images. Labels and timing marks are outside each crop.

For the Windows checks we used a test-only version of the console relay with a 92 × 240 buffer to prevent scrollback loss. It sampled `CONOUT$` every 5 ms and fed the control sequences to the same cell checks. The displayed panels remained at their normal sizes. We waited for the complete footer when a view change split across reads. The test compared the old and new extracted programs and repeated with motion off and reduced motion on. Timing measurements are subject to terminal quantization and scheduling.

### Regression checks

- Formatting, Clippy on both targets and workflow lint passed. The six dashboard pages ran at 35 terminal sizes in dark, light and monochrome. Linux tested hover, keyboard, resize and focus, plus all six read-only MCP tools, offline tracing, 32 replay seeds and 258,934 calendar buckets in 598 time zones. The TUI, CLI and MCP agreed on the initial totals and each of 97 appends.
- A one-second auto-collapse setting closed **Overview** in 1.013 seconds during its 1.29-second wave. The test waits for the time zone to appear, then for the compact footer. It also checks that focus loss and pinning suspend collapse.
- The simulated Codex service provided 68% weekly and 23% short-term usage. We exercised the countdown, manual refresh, stale values, sign-out, owner isolation, a stopped server and recovery. A 0.2.0 cache survived opening in 0.2.1, going back to 0.2.0 and returning to 0.2.1. Configuration and cache bytes stayed unchanged. MCP issued no extra usage requests.
- Both the manual Windows folder migration and the local release fixture preserved a light theme, motion off, custom metric order, 2,727 tokens, three responses and six MCP tools. The next scan parsed zero bytes. We also staged, applied, rolled back and reapplied the Windows package.
- See the [performance results](PERFORMANCE.md#version-021) for idle CPU, memory, output and the first Wine key above 100 ms. A signed-in limits check, personal logs, a clean native Windows runner and a private GitHub release remain unverified.

### Repeat the motion checks

Use Rust 1.100.1 with the locked dependency set. The PTY test used Python 3.12.14, pexpect 4.9.0 and pyte 0.8.2. The measurement also used psutil 7.2.2. With a local cache, run the following from the source root.

```sh
cargo fmt --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked --offline
cargo build --release --locked --offline --bin toktock --example quota_fixture
python scripts/motion_check.py target/release/toktock
python scripts/motion_check.py target/release/toktock --measure 25
python scripts/terminal_check.py target/release/toktock --sizes
python scripts/quota_terminal.py target/release/toktock target/release/examples/quota_fixture
```

Pass `--baseline /path/to/previous/toktock` to the first motion command to compare resting cells with 0.2.0. Without it the test compares with a separate launch of the current build with motion off. The [quota and regression commands](#repeat-the-checks) below also apply.

To recreate this Windows candidate on Linux, use the [GNU cross-build tools](#cross-compile-the-windows-build-on-linux) and the timestamp for this release.

```sh
SOURCE_DATE_EPOCH=1797729300 python packaging/windows/build.py --cross
python packaging/windows/test_publish.py --package
```

For [native Windows testing](#build-and-test-on-windows), run the Windows checks from a fresh extraction. Start with a 76 × 5 window and watch both Ts. Enlarge to 84 × 26 and press `Enter`. Check that the wave reaches the last K and stops. Enable **Loop logo**, then resize, change focus and open another page. Turn on **Reduce motion**, save and restart. Both logos should now stay still. Check the pointer and keyboard independently.

## Historical results for 0.2.0

We added Codex limits to 0.1.2 at `c4ea6ffc97b58ea00aca5b010773b7a3f3f03fb8`. Tests ran in Codex Cloud on 2026-12-20 UTC. The portable preview targets Windows x64 GNU. The Windows executable ran under Wine 10. The Linux executable ran directly. Neither used personal session logs.

**What the readings prove.** The real Codex CLI 0.172.0-alpha.2 on both platforms reported a signed-out account in an isolated environment. Both App Servers accepted the stdio handshake, reported an empty session list and returned -32600 for the signed-out usage request. Both TokTock builds showed unavailable, with no new quota database. All percentages below come from synthetic replies based on the [installed protocol and upstream source](LOG_FORMAT_RESEARCH.md#codex-account-limits-investigated-for-020). A signed-in comparison with the service and the official CLI remains open.

### Codex limit acceptance cases

| Case | Observed result |
|---|---|
| 1. Weekly 68% | Compact and Overview showed 68% used with 17 of 25 cells filled. CLI and MCP reported 32% remaining. |
| 2. Endpoints | A real zero left the track empty. At 100% the track filled completely. Missing readings had no bar. |
| 3. Reversed slots | Both orders returned the same seven-day and five-hour values. Additional IDs stayed separate. |
| 4. Weekly only | A single 10,080-minute window worked in either slot. Unrecognized durations stayed in history. |
| 5. Null short term | The 5h row disappeared. Its MCP fields were null. A short-only response left the weekly percentage null. |
| 6. Local time | The same UTC reset at 2024-01-01 18:30:00 displayed as 2024-01-02 03:30:00 in Asia/Tokyo. |
| 7. Reset crossed | A running terminal kept 68% with `STALE` and `due` across the supplied deadline. Zero appeared only after a new read returned zero. |
| 8. Server stopped | Help remained responsive during a hung RPC. Exit during a read released the child. A damaged token database left the separately verified limits visible. |
| 9. Reconnect | The worker recovered from a crash, an eight-second timeout and a simulated profile change. A burst of 64 sparse notifications produced one extra full read. |
| 10. No duplicates | Repeated readings updated one capture. Tests covered different replies in one second, retention, rollback during pruning and untouched foreign databases. |
| 11. Account isolation | Two users sharing a workspace and one user in two workspaces stayed separate. Missing identity, conflicting replies, provider changes, logout and account changes during requests suppressed unrelated readings. |
| 12. MCP | Forty consecutive quota calls shared one identity connection. No request refreshed limits or changed the cache. After 30 idle seconds the child exited. Reopening checked the current account. This also worked with no token database or UI. |
| 13. Compact | Tested 12 to 76 columns in a live terminal. No short-term usage or reset appeared. The three calendar totals remained readable for the sample values. |
| 14. Expanded | Hover, pinning, keyboard and mouse refresh, scrolling and resize preserved the layout. The countdown advanced locally. Focus loss with motion off produced no timer output. |
| 15. Resources | The [measured runs](PERFORMANCE.md) kept one child, reused one unchanged snapshot and showed no sustained increase in resource counts. The server in these runs was a test double. |

The worker coalesced 25 manual requests during a slow read. A concurrent command using the same home made no additional usage request. The CLI and MCP preserved stale status across process restarts after a connection error, a rejected plan and a removed method. Tests covered invalid or oversized frames, missing CLI, failure messages containing private test strings, credential-like bucket IDs, unsupported profiles, expired and future timestamps, duplicate windows and direct API permission signals at 0%, 68% and 100%.

### Compatibility and packaging

- The Linux and Windows Rust suites each passed 136 tests. Formatting, Clippy, actionlint and release checks passed. The token database stayed at schema version 4. The new database survived a token index rebuild unchanged.
- With both online features off, Linux system call tracing found no Internet sockets or other program launches during the interactive dashboard, one-shot rendering, scans, summaries, session queries, diagnostics, MCP and `quota --refresh`.
- The scope checks rejected conflicting API credentials or endpoint overrides, a relative `CODEX_HOME`, relative executable search paths, the working directory and the portable folder. Linux refused symlinks at the quota file or any of its three SQLite sidecar paths before a usage request. The token database stayed byte-identical.
- Three Wine runs confirmed that the last identity child exited with code 0 when the MCP client closed. A first test had tried to remove the empty working directory while Wine still held it. The harness now checks the process handle and retries only that directory's sharing violation for up to 1.5 seconds. The three observed release delays were 31.7, 41.2 and 41.6 ms.
- Terminal checks covered six pages at 35 sizes across three themes. The additional quota checks covered both truecolor and 256-color themes and monochrome ASCII. English checks included 44 terminal states, 16 CLI help screens, six CLI failures, six MCP descriptions and invalid requests, plus all nine bundled guides. See [the display guide](DESIGN_SYSTEM.md).
- The 0.2.0 tests used two Linux terminals at 76 × 5 and 84 × 26 to check both logos and synthetic usage.
- Windows input records under Wine exercised pointer movement inside and outside the frame, loss and return of focus and idle collapse. Seven color and border combinations passed the Windows console rendering checks. Three concurrent MCP readers made 723 calls through eight token commits.
- We kept a Linux terminal open across midnight on December 19–20 in `Atlantic/Cape_Verde`. The TUI, CLI and MCP agreed as today's total dropped from 19,739 to zero. The week and month stayed at 197,814 and 293,125. Appending a 1,234-token response increased all three totals by 1,234. The Codex meter stayed at 68% through both changes. One usage read supplied the same capture time and both reset times.
- The Python MCP SDK 1.29.0 and both official CLIs called all six tools. Isolated Codex CLI 0.172.0-alpha.2 and Claude Code 2.1.353 wrote synthetic records totaling 2,760 tokens. The Linux and Windows readers agreed. The calendar suite compared 258,934 buckets across 598 zones. We also ran 32 correction and replay cases and 97 live append steps.
- We carried a light theme, disabled logo motion, a custom metric order, three responses and 2,727 tokens from 0.1.2 through a fresh extraction. The next scan parsed zero bytes. The old configuration, database and executable stayed intact. A local GitHub CLI fixture exercised download, verification, staging, application, rollback and reapplication. We checked the five existing tools on 0.1.2 and all six on 0.2.0. A separate disposable test build exercised damaged downloads, backup checks, migration and recovery. Neither test executable is in the ZIP.

### Repeat the checks

Use the platform setup below and a local dependency cache. The fixture runs over stdio without network access. The Python terminal cases use `pexpect`, `pyte` and `psutil`. Keep Python assertions enabled. The optional signed-out probe needs Bubblewrap, a Linux network namespace and the native Codex CLI on `PATH`.

```sh
cargo fmt --check
cargo clippy --locked --offline --all-targets -- -D warnings
cargo test --locked --offline
cargo build --locked --offline --release --bin toktock --example quota_fixture
app=target/release/toktock
mock=target/release/examples/quota_fixture
python scripts/quota_check.py "$app" "$mock"
python scripts/quota_check.py "$app" "$mock" --idle
python scripts/quota_terminal.py "$app" "$mock"
python scripts/quota_terminal.py "$app" "$mock" --palette
python scripts/quota_terminal.py "$app" "$mock" --reconnect 24
python scripts/quota_terminal.py "$app" "$mock" --soak 1210 --interval 300
python scripts/quota_protocol.py "$app" --codex "$(command -v codex)"
python scripts/offline_check.py "$app"
python scripts/motion_check.py "$app"
python scripts/terminal_check.py "$app" --sizes
python scripts/visual_check.py "$app"
python scripts/settings_check.py "$app"
python scripts/mcp_client.py "$app"
python scripts/calendar_check.py "$app"
python scripts/replay_check.py "$app" --seeds 32
python scripts/midnight_check.py "$app" --timezone Asia/Tokyo --updates-only 97
```

For native Windows, build and test the extracted package as described below. Run these additional commands in PowerShell from the source root after building the ZIP. The example is a test executable and never ships in the portable package.

```powershell
cargo build --locked --target x86_64-pc-windows-msvc --example quota_fixture
$zip = "dist/TokTock-Windows-x64.zip"
$mock = "target/x86_64-pc-windows-msvc/debug/examples/quota_fixture.exe"
python scripts/quota_check.py $zip $mock --windows-ui
python scripts/quota_check.py $zip $mock --idle
python scripts/quota_check.py $zip $mock --windows-soak 610
```

### Checks still open

- Native Windows x64, Windows Terminal, the user's own logs, private Windows Actions and an authenticated GitHub release remain unverified. Tests with synthetic replies and Wine do not establish live service performance or hardware compatibility.
- For a signed-in comparison, use an existing supported ChatGPT login and the same workspace in Codex and TokTock. Open Codex's status display, enable **Codex limits**, press `l` and compare read times, durations, resets and percentages. If Codex shows a percentage left, compare it with `remaining_percent` from `.\toktock.exe quota`. Near a reset, take both readings again. Check both the five-hour and seven-day windows if available. Never include account details or a raw RPC transcript in a test report.

## Historical results for 0.1.2

We tested the Linux x64 release and the Windows x64 GNU executable under Wine 10 in Codex Cloud on 2026-12-19 UTC. The tests used synthetic files only. The Windows ZIP is a portable preview. A clean native Windows build, interactive use in Windows Terminal, and comparison with the user's own logs remain open.

### Display and language

- The Linux and Windows Rust suites each passed 124 tests. The Windows suite ran under Wine. Formatting and Clippy checks passed.
- The POSIX terminal tests covered six pages at 35 sizes in dark, light, and monochrome themes. They checked minimum-size prompts, long model names, shares, exact counts, keyboard input, hover, focus, and restoration after resize. Eleven color and border combinations passed.
- The motion check compared five later samples against the first for each logo in both themes and color depths. In truecolor, 24 TT cells and 217 TOKTOCK cells changed color. Every glyph and every cell outside the logo stayed identical. In 256 colors the smaller palette changed fewer cells. The test checked both halves of each wordmark.
- The terminal sent no idle frames during the half-second checks for hidden logos, focus loss, the settings editor, and disabled animation. The saved choice survived a restart. Enabling motion restored the effect. Monochrome, `NO_COLOR`, ASCII, `TERM=dumb`, and 16-color modes stayed still.
- Under Wine, the extracted program emitted changing block colors in dark and light truecolor and in dark 256-color mode. Monochrome ASCII, color ASCII, 16 colors, and `NO_COLOR` produced no idle frames after startup settled. A separate Windows console test sent movement and focus records. It verified hover boundaries and idle collapse after focus returned.
- We checked 39 terminal snapshots, including the 27 default settings rows, date entry, and validation errors. We inspected 15 CLI help screens, six CLI failures, diagnostics, all five MCP descriptions and error replies, and the nine bundled guides. The application's English text leaves model names and paths as supplied. The source retains Japanese examples in tests that check Unicode input.

The 0.1.2 checks found 64 distinct color states per logo in two terminal views at 76 × 5 and 84 × 26. The surrounding cells stayed unchanged.

### Compatibility and updates

- Version 0.1.1 opened three recorded responses worth 2,727 tokens. The test selected the light theme and changed the order of the totals. A fresh 0.1.2 extraction read the copied settings and database, preserved the order and totals, and parsed zero bytes on its next scan. The five MCP tools returned consistent data.
- An offline GitHub CLI fixture let the 0.1.1 updater download and verify the 0.1.2 ZIP, apply it, restore the exact 0.1.1 executable, and apply it again. The database and configuration stayed intact. For a saved opt-out, see the [older configuration format](UPDATES.md#restore-the-previous-version).
- The 0.1.2 updater kept automatic downloads off by default. A separate test build used a higher version number to exercise staging, damaged downloads, database migration, recovery, and rollback. That test build is excluded from distribution. The ordinary Linux commands, interactive dashboard, and MCP produced no Internet socket calls in the offline check.
- The Python MCP client verified all five tools, time-zone changes, model privacy, updates, and reconnects. Three concurrent readers under Wine made 727 calls across eight commits. Calendar checks compared 258,934 buckets across 598 zones. The [resource measurements](PERFORMANCE.md) include a Wine key press that exceeded 100 ms.

### Repeat the 0.1.2 checks

Use the development dependencies and platform setup below. Run these commands from the source directory on Linux. The motion check needs `pexpect` and `pyte`. It only uses temporary synthetic data.

```sh
cargo fmt --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
cargo build --release --locked
python scripts/motion_check.py target/release/toktock
python scripts/terminal_check.py target/release/toktock
python scripts/terminal_check.py target/release/toktock --sizes
python scripts/visual_check.py target/release/toktock
python scripts/settings_check.py target/release/toktock
python scripts/mcp_client.py target/release/toktock
python scripts/calendar_check.py target/release/toktock
python scripts/replay_check.py target/release/toktock --seeds 8
python scripts/offline_check.py target/release/toktock
```

## Historical results for 0.1.1

On 2026-12-19, we tested the Linux build in Codex Cloud and ran the Windows x64 executable under Wine 10.

**Windows acceptance remained open.** The tests covered neither a clean Windows installation nor the user's own logs.

We used synthetic data. The [log format research](LOG_FORMAT_RESEARCH.md) identifies the source fields and the values excluded from totals.

### Scope and results

We compared 0.1.0 at `e6cb57b` with the interface and test changes in `ba27875`. Launch commands, key bindings, collection, aggregation, database and configuration formats, MCP, and updates stayed the same.

| Check | Environment and result |
|---|---|
| Comparison with 0.1.0 | Both versions opened the same synthetic logs in a Linux pseudoterminal at 76 × 5 and 84 × 24 (columns by rows). The shares and totals matched. Today had 19,739 tokens, the week 237,209, and the month 293,125. |
| Small screens | Rust tests covered 390 combinations of 12 to 76 columns and 3 to 8 rows. We fixed a clipped unit at 12 × 8. When the three periods cannot fit, as at 12 × 3, TokTock asks for more space. |
| Themes and characters | The Linux executable ran with 11 color and border combinations, including monochrome, `NO_COLOR`, ASCII, 16 colors, 256 colors, and true color. We checked the logo threshold at 69 × 24, 70 × 22, and 70 × 23. See the [design notes](DESIGN_SYSTEM.md). |
| Model names and large totals | For two synthetic names with a long shared prefix, we checked the `max` and `mini` suffixes and percentages. Rendering tests included long Japanese names. The collector kept its model ID restrictions. At 60 columns, a full 16-digit count took priority over the logo. |
| Keys and resizing | In a pseudoterminal, we visited six screens at 35 sizes per theme across three themes. We checked the totals again at 84 × 24. We also tested a collection path containing Japanese characters, period order, saving settings, and restart. |
| Mouse | In Xfce Terminal on Linux in the cloud, moving into the frame expanded the view. Inactivity collapsed it. We tested pinning, trend selection, the provider view, returning from settings, shrinking the window, and quitting. After the minimum-width fix, we repeated the check in a pseudoterminal. |
| Automated tests | Linux x64 and Windows x64 under Wine 10 each passed 120 Rust tests. We ran Clippy for both targets and rustfmt on Linux. Linux checks covered 32 input orders, 598 time zones, and 258,934 intervals. |
| CLI and MCP | With external traffic blocked, the official CLIs wrote synthetic responses worth 110 Codex tokens and 2,650 Claude Code tokens, or 2,760 total. Both builds read the logs and served all five tools. We corrected the MCP test to check all three periods when names and values shared a line. |
| Network activity | The seven default Linux paths launched no external command and opened no internet socket. After we enabled automatic downloads in settings, a simulated GitHub CLI supplied a verified ZIP. TokTock staged it and stopped before installation. |
| Concurrent reads | We extracted the ZIP and used a Wine pseudoconsole. Three MCP connections issued 703 queries during eight writes. None returned uncommitted values. |
| Appends | On Linux and under Wine, we compared all three totals at startup and after each of 97 appends. The TUI, CLI, and connected MCP client agreed on all 98 checks. The 0.1.0 record below covers an actual date change. |
| Performance | The [0.1.1 measurements](PERFORMANCE.md) cover startup, switching screens, idle load, and initial and repeat scans of 1,000 files. |

### Settings and database migration

We ran the Windows build under Wine 10. We started from the 0.1.0 ZIP and imported two synthetic logs with three responses totaling 2,727 tokens. We selected the light theme and changed the period order to month, day, week.

- For the [local ZIP upgrade](UPDATES.md), we copied the old `config` and `data` directories into the new installation. We compared the settings and database hashes before launch. We then checked the period order, CLI totals, and all five MCP tools. The hashes of the old settings, database, and executable stayed the same.
- The updater downloaded and staged the 0.1.1 ZIP through a test GitHub CLI. We applied it, restored 0.1.0, and applied it again. Replacing the executable preserved the settings and database hashes. The next scan parsed 0 new bytes.
- We also used a test build labeled 0.1.2 to check migration and rollback from 0.1.1. This was a fixture for the 0.1.1 tests. Network failures, a damaged ZIP, and damaged recovery files stopped installation of invalid files. The package excluded the test executable and the simulated GitHub CLI.

### Outstanding checks at 0.1.1

Tests still needed a standard Windows account for extraction and launch (AT-15), and Windows terminals for key input, hover, fonts, and character widths (AT-19). A real private release and the user's logs also remained untested. The Wine pseudoconsole received Windows input events. Native terminals and a Windows runner require separate checks.

## Historical acceptance criteria for 0.1.0

The update tests in this section used a temporary 0.1.1 version number on the 0.1.0 source. The preceding section covers the later 0.1.1 interface.

**Pass** means the result matched the expectation under the stated conditions. **Partial** means some environments remained untested. Linux and Wine each passed 118 Rust tests. Some tests differed by OS.

| ID | Result | Evidence |
|---|---|---|
| AT-01 | Pass | In `tests/cli.rs`, 10 reads in separate processes returned the same total. An unchanged scan parsed 0 bytes. |
| AT-02 | Pass | In `tests/import.rs`, cumulative values, increments, and records with a response ID described one response. Copies in separate files and restarts preserved a single count. Tests included offsets of 5 and 5.001 seconds, ties, and missing timestamps. |
| AT-03 | Pass | In `tests/accounting.rs`, 100 input tokens included 40 cache reads and 60 writes. The 10 output tokens included 5 reasoning tokens. The total was 110. |
| AT-04 | Pass | When Claude split a response across lines and corrected output downward, only the final confirmed amount counted. Ambiguous records stayed pending. |
| AT-05 | Pass | The collector distinguished a missing newline, damaged lines, and lines over 8 MiB. It accepted appended data and the next valid line. |
| AT-06 | Pass | Tests covered truncation, append after overwrite, copying, deletion, and recreation. The collector distinguished discovery failures from deletion. Diagnostics listed retained history. |
| AT-07 | Pass | `tests/periods.rs` covered a Monday that began both a year and a month in Japan, a leap day, daylight saving time, and a skipped local date. The clock checks below cover midnight and Python time zone data. |
| AT-08 | Pass | We changed Japan time to UTC in the TUI. All three displayed totals matched the CLI and MCP before and after the change and after an append. |
| AT-09 | Pass | Tests covered unknown models, incomplete breakdowns, missing times, and unsupported formats. Undated usage remained in diagnostics and outside period totals. |
| AT-10 | Pass | We used dark, light, and monochrome themes at 35 sizes each in a Linux pseudoterminal. We checked the three totals again at 84 × 24. With hover off, a key expanded the view. Selecting a trend bar preserved its height. |
| AT-11 | Pass | Tests covered pointer movement inside the frame, inactivity, pinning, settings, date editing, and focus loss and return. Terminal-specific results follow. |
| AT-12 | Pass | Invalid values, concurrent edits, and write failures preserved the original settings. We edited a long Japanese path, added and removed sources, and rebuilt the database. On the Windows build, blocking file replacement caused a failure. Releasing the block allowed a retry. |
| AT-13 | Pass | With the TUI running, we connected, appended 30 tokens, disconnected, and reconnected. On the Windows build, three concurrent clients saw no uncommitted values. |
| AT-14 | Pass | The Python MCP SDK, Codex CLI, and Claude Code each called all five tools. Every stdout line parsed as JSON. |
| AT-15 | Partial | Under Wine, we extracted the ZIP into a new folder with Japanese characters and spaces and launched it from another directory. [IsUserAnAdmin](https://learn.microsoft.com/en-us/windows/win32/api/shlobj_core/nf-shlobj_core-isuseranadmin) returned true under Wine. A standard Windows account remained untested. |
| AT-16 | Pass | We increased the total size of 1,000 files on Linux from about 19 MiB to about 316 MiB. See the [measurement methods and results](PERFORMANCE.md). |
| AT-17 | Pass | Tests covered parent and child sessions, multiple sessions, and inherited copies of one response. TokTock left responses unattributed when it lacked evidence for either parent or child. |
| AT-18 | Pass | We killed the process during a WAL write. Restart and rescan produced no duplicates. A database write failure rolled back the read offset. Quitting with a key during the first scan and restarting imported the remaining data. |
| AT-19 | Partial | Keyboard input worked in a Linux terminal, a pseudoterminal, and Wine. Windows Terminal, VS Code, and the legacy console remained untested. |

### Terminal coverage

| Environment | Observations | How to use the results |
|---|---|---|
| Xfce Terminal on Linux | Moving the actual pointer into the frame expanded the view. It collapsed after 8 seconds. We tested pinning, trends, breakdowns, settings, and quit. | Use hover or `Enter`. |
| Linux pseudoterminal | Automated checks covered mouse motion and focus events, resizing, keys, monochrome, and ASCII borders. | Use these tests to reproduce the output and controls. |
| Wine 10 ConPTY | A helper connected input and output explicitly. Tests covered startup, trends, settings, diagnostics, and quit. Windows mouse motion and focus events worked. Hover via terminal escape sequences remained unconfirmed. Wine lacked the resize API. | Keys worked. Pointer movement on native Windows remained untested. |
| PowerShell in Windows Terminal and the VS Code integrated terminal | Untested. PowerShell is the shell. The terminal determines whether it sends motion events. | If pointer movement does nothing, press `Enter`. You can disable hover in settings. |
| Legacy Windows consoles and terminals with display issues | Color, borders, and mouse input may vary. | Try monochrome, ASCII borders, or `tui --once`. The 0.1.0 interface required a font with Japanese glyphs. |

We sampled sizes between 1 × 1 and 130 × 48. After each resize, we visited the overview, trends, breakdowns, diagnostics, help, and settings. At 24 × 8 and 47 × 5, the compact view showed all three totals and shares together. After an extreme reduction, restoring the size restored the original view.

After extraction, `packaging/windows/console_events.py` used [WriteConsoleInputW](https://learn.microsoft.com/en-us/windows/console/writeconsoleinput) in a test pseudoconsole. Moving outside the frame left the view unchanged. Moving inside expanded it. The view stayed open after 9 seconds without focus. After focus returned, inactivity collapsed it. This test cannot establish whether a physical terminal sends pointer motion events.

Wine 10 left control characters in the pseudoconsole buffer even with [virtual terminal processing](https://learn.microsoft.com/en-us/windows/console/setconsolemode) enabled. Wine inserted line breaks and replaced spaces with erase commands. Removing just the line breaks shifted columns during incremental redraws. For the midnight and repeated append checks, we read the test console buffer with [ReadConsoleOutputCharacterW](https://learn.microsoft.com/en-us/windows/console/readconsoleoutputcharacter) and replayed the output with `pyte`. Character widths and layout in Windows Terminal remained unverified.

### Totals and data integrity

#### Collection and rebuilds

- In `scripts/native_logs.py`, the official Linux CLIs and the Windows CLIs under Wine wrote synthetic responses. Codex CLI wrote both record formats. Claude Code split one response across two lines. We read both sets with both TokTock builds. Restart and full verification preserved 110 and 2,650 tokens, or 2,760 in total. One model came from the turn, one from a response, and 0 were unknown.
- When the new build opened a schema 3 database created by `4f12382` in read-only mode, it requested migration and left the database unchanged. After `scan` migrated it to schema 4, the original backup was readable. A write attempt by the older build left the migrated database intact.
- The package test used two files from Codex and Claude Code with three responses. The 2,727 tokens included 2,041 cache reads, 560 writes, and 5 reasoning tokens. At a fixed time, we cross-checked the three CLI periods, MCP model totals, and the sum of 24 buckets.
- In `scripts/settings_check.py`, we added three paths with Japanese characters and spaces in the TUI. We changed the period order and theme, selected provider shares, restarted, and compared the values with the CLI. Removing one source kept 37 responses. Diagnostics listed one retained file. After `rebuild`, 36 responses remained. Each period decreased by 110 tokens. The original database stayed intact.
- The `scripts/replay_check.py` test generates eight sessions per provider with 30 responses each. Counts before adding duplicates and corrections define the expected result. We ran 32 input orders on Linux and four on the Windows build under Wine. For all 480 responses per run, breakdowns and totals matched after partial writes, appends, restarts, copies, deletion of the originals, and full verification.

#### Time zones and date changes

- The `scripts/mcp_client.py` test places 101 tokens in a time range that belongs to today in just one zone. At test time in Japan, the day, week, and month totaled 19,739, 237,310, and 293,226. In UTC they totaled 19,840, 197,915, and 293,226. After appending 30 tokens, the totals were 19,870, 197,945, and 293,256. The week and month depend on the run date.
- The `scripts/calendar_check.py` test used [Python zoneinfo](https://docs.python.org/3/library/zoneinfo.html) and `tzdata` 2026.6 to calculate day, week, and month boundaries for 598 zones in IANA 2026f. Of 1,472 imported responses, 1,462 fell within a query range spanning 2026 and adjacent dates. Starts, ends, counts, and totals matched for all 258,934 MCP intervals. An earlier build, `3efe1b6`, returned the start of 2026-09-21 in Casablanca one hour early in UTC.
- With `scripts/midnight_check.py`, we left the terminal and MCP open across midnight on 2026-12-19 to 2026-12-20 without changing the host clock. We tested Linux in `Asia/Kabul`. Next, in `Asia/Dubai`, we ran two Linux instances and two Windows instances under Wine. With no log changes, today's total fell from 12,345 to 0. The week stayed at 12,655 and the month at 12,768. After we added 67,890 tokens, the TUI, CLI, and MCP all reported 67,890, 80,545, and 80,658.
- The four `Asia/Dubai` runs started at different times and used the default 15-second scan interval. After midnight, today's total reached 0 in 0.572 and 13.019 seconds on Linux and in 0.904 and 4.302 seconds under Wine. Scan timing affects the delay. These results cannot establish a speed difference between operating systems.

#### MCP connections and appends

We set both Linux and the Windows build under Wine to `Asia/Tokyo`. We compared the TUI, CLI, and connected MCP client at startup and after each of 97 appends. On all 98 checks, the three period totals matched the input. The final day, week, and month totals were 195,042, 207,697, and 207,810.

The Python MCP SDK 1.29.0, Codex CLI 0.172.0-alpha.2, and Claude Code 2.1.353 each called all five tools. The [MCP contract](MCP_CONTRACT.md) describes the connection steps and the data returned.

With external traffic blocked, we tested client registration, queries, and removal. We paired Linux clients with the Linux server and Windows clients with the Windows server under Wine. The executable path contained Japanese characters and spaces. The synthetic responses totaled 2,760 tokens. Codex queried via `app-server`. Claude Code followed a `tool_use` instruction from a local mock server. The weekly total, provider and model breakdowns, sum of seven daily intervals, sessions, and collection status matched the CLI. Hashes of the executable, settings, and database stayed the same. The test used no external AI model.

With the Windows ZIP extracted under Wine, we connected the Python MCP SDK to three servers at once. A separate process imported eight batches of 200 Codex responses. Across 938 queries, each connection checked the values before and after every update and the total for an unrelated session. The final database held 1,000 Claude Code responses, 1,800 Codex responses, and 280,000 tokens. It passed the integrity check.

To repeat the test on Windows with only the Python standard library, use `packaging/windows/parallel_mcp.py`. Under Wine, the script made 747 queries over three connections. The count varies with write time. Each read must return a committed value from either side of the transaction. The breakdown must add up to that value.

### Updates and packaging

On Linux, we used `strace` 6.13 for seven paths, including normal startup, `tui --once`, `scan`, `doctor`, `summary`, `sessions`, and `mcp`. With default settings, none launched an external command or created an IPv4, IPv6, or packet socket. On normal startup, we waited 32 seconds after the first totals appeared. As a control, the trace detected an unconnected socket created by Python. An explicit `update check` reached a test `gh` and reported its simulated failure to the user.

On Wine 10, we ran `strace -ff -e trace=socket,connect,execve,execveat` on commands from the extracted ZIP and a normal pseudoconsole launch. Even the control, running only `echo` in `cmd.exe`, created seven IPv4 UDP sockets per Wine startup. It also recorded two `connect` calls by `wineboot.exe` to port 0. No test recorded connections to other IP ports. Network activity on native Windows remained untested.

We simulated GitHub CLI responses locally. In the Linux TUI and the Windows TUI under Wine, we toggled automatic downloads. The default configuration made no requests. After enabling and saving the setting, TokTock downloaded and verified the ZIP and stopped before applying it. It skipped a second download of the same package. After we disabled the option, startup no longer checked for updates. Neither `scan`, `doctor`, nor `tui --once` checked for updates.

On the Windows build under Wine, we applied the test build labeled 0.1.1, restored 0.1.0, and reapplied the update. Tests covered network failure, a mismatched release source, damage during download and after staging, and damaged rollback files. TokTock rejected files it could not verify. The settings and database hashes stayed unchanged. A real private release and GitHub Actions still required testing.

After replacing the executable, we used `scan` to migrate schema 1 to 4. We checked the backup, the total of 2,727 tokens, and the 0 bytes parsed on rescan. Restoring a copy of the backup under a different name preserved both the database and the backup.

We also used a schema 3 database from Windows development build `c041883`. The test build labeled 0.1.1 migrated it to schema 4. After rollback, the old build stopped and left schema 4 unchanged. Following the [recovery instructions](../documentation.md), we copied the schema 3 backup to `data/recovered.sqlite3`. The older build ran `scan --verify` and `doctor` and returned 2,727 tokens. The retained schema 4 database kept its original hash.

We ran 14 packaging tests with both a synthetic ZIP and the built Windows ZIP. GitHub responses were simulated. After draft creation, the tests changed repository visibility to public, moved `main`, created a tag, reran Windows tests, or changed downloaded content. Each case left the draft unpublished. The test conditions follow the GitHub APIs for [workflow runs](https://docs.github.com/en/rest/actions/workflow-runs#get-a-workflow-run) and [release assets](https://docs.github.com/en/rest/releases/assets#get-a-release-asset).

## Reproduce the 0.1.1 checks

Use the 0.1.1 source tree and run these commands from its root. The original tests used Rust 1.100.1 with `Cargo.lock`. The Linux terminal tests used Python 3.12, pexpect 4.9.0, pyte 0.8.2, mcp 1.29.0, and tzdata 2026.6. The last two commands require Codex CLI and Claude Code. They use temporary settings and leave your configuration unchanged.

```sh
cargo fmt --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
cargo build --release --locked
python scripts/replay_check.py target/release/toktock --seeds 32
python scripts/terminal_check.py target/release/toktock
python scripts/terminal_check.py target/release/toktock --sizes
python scripts/visual_check.py target/release/toktock
python scripts/settings_check.py target/release/toktock
python scripts/midnight_check.py target/release/toktock --timezone Asia/Tokyo --updates-only 97
python scripts/offline_check.py target/release/toktock
python scripts/mcp_client.py target/release/toktock
python scripts/calendar_check.py target/release/toktock
python scripts/client_check.py target/release/toktock
python scripts/native_logs.py target/release/toktock
```

To test an actual date change, run `scripts/midnight_check.py` about five minutes before midnight in the selected zone. Omit `--updates-only 97`. On Windows, pass `dist/TokTock-Windows-x64.zip` in place of the executable. This test needs `pyte` and `tzdata`. Add `--console-bridge` only under Wine 10.

### Generate logs with the official CLIs

The Linux x64 test `native_logs.py` used `bwrap` (bubblewrap), Python 3, Codex CLI 0.172.0-alpha.2, and Claude Code 2.1.353. Use `--codex` and `--claude` to supply paths to the standalone CLI binaries. Launcher scripts are unsuitable. The test exits if it cannot block external traffic. If TokTock targets the same OS as both CLIs, the script also tests MCP registration, queries, and removal after checking the synthetic logs.

For Wine, prepare the `usr` directory from Debian's Wine 10 package, an x64 `zlib1.dll`, and both Windows CLI binaries. We checked the official npm packages `@openai/codex@0.172.0-alpha.2-win32-x64` and `@anthropic-ai/claude-code-win32-x64@2.1.353` against the registry's SHA-512 values at download time.

Set `WINE_USR` to that directory. Set `CODEX_EXE` and `CLAUDE_EXE` to the binary paths. The test creates a fresh Wine environment for each run. Build the Windows target first or point the commands at the executable extracted from the matching ZIP.

```sh
python scripts/native_logs.py target/x86_64-pc-windows-gnu/release/toktock.exe \
  --codex "$CODEX_EXE" --claude "$CLAUDE_EXE" --wine-usr "$WINE_USR" \
  --also target/release/toktock
python scripts/native_logs.py target/release/toktock --wine-usr "$WINE_USR" \
  --also target/x86_64-pc-windows-gnu/release/toktock.exe
```

### Cross-compile the Windows build on Linux

The original build used Rust 1.100.1, Python 3.12.14, zlib 1.3.2, and `objdump` from GNU binutils 2.44. Extract the source into a fresh directory and activate a dedicated virtual environment before running these commands.

```sh
rustup target add x86_64-pc-windows-gnu
uv pip install cargo-zigbuild==0.25.1 ziglang==0.15.2
SOURCE_DATE_EPOCH=1797717600 python packaging/windows/build.py --cross
sha256sum target/x86_64-pc-windows-gnu/release/toktock.exe
python packaging/windows/test_publish.py --package
```

We set [SOURCE_DATE_EPOCH](https://sourceware.org/binutils/docs/ld/Options.html) to 2026-12-19 at 22:00 UTC to fix the executable timestamp. The 0.1.1 GNU executable had SHA-256 `fa0809937c15d8b97818933c7f446f7bef779dbc285974e930b086d1562fbae2`. Rebuild the ZIP with the documentation for the same version. Compare it with the distributed `.sha256` file. Changing the timestamp in a previous build directory may leave the existing linked executable in place.

### Build and test on Windows

For development, use the Visual Studio C++ Build Tools, Windows SDK, the MSVC toolchain for Rust, and Python 3.13. These commands build the ZIP and test the extracted program and rollback. Running the portable ZIP requires none of these development tools.

```powershell
cargo test --locked --target x86_64-pc-windows-msvc
python packaging/windows/test_publish.py
python packaging/windows/build.py
python packaging/windows/test_publish.py --package
python packaging/windows/smoke.py --console
python packaging/windows/console_events.py
python packaging/windows/parallel_mcp.py
python packaging/windows/performance.py --busy --repeats 1
python scripts/replay_check.py target/x86_64-pc-windows-msvc/release/toktock.exe --seeds 4
python packaging/windows/update_check.py --console
```

For a manual check, sign in as a standard Windows user.

1. Extract the ZIP into a new writable folder and run `.\toktock.exe`.
2. Move the pointer inside the frame. After 8 seconds of inactivity, check that the view collapses.
3. Try `Enter`, `Space`, `2`, `3`, `4`, `Esc`, and `d` in that order.
4. Reduce both the width and height of the window, then restore its size.
5. Press `q` to return to the terminal. Run `.\toktock.exe doctor` to check the database.
