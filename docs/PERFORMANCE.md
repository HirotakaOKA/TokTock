# Startup, collection, and idle resource use

## Version 0.2.1

These measurements come from Codex Cloud on 2026-12-20 UTC. The Linux x64 host ran kernel 6.18.64 with five logical CPUs. Other tests ran on the same host. Wine 10 used a console bridge with the Windows x64 GNU executable. Terminal timings measure receipt of output. They exclude drawing pixels on a physical display.

### When the logo stops

We observed four fresh truecolor Linux terminals for 25 seconds each after a 1.75-second warmup. The scan interval was 3,600 seconds. Quota and update checks stayed off. No periodic minute refresh fell within a sample. The two loop cases deliberately repeated the default 24 fps motion. The other two used the normal single pulse.

| View | Motion during sample | CPU on one core | RSS in KiB, start / end | Terminal bytes |
|---|---|---:|---:|---:|
| Compact, 76 × 5 | Finished | 0.023% | 8,388 / 8,388 | 0 |
| Overview, 84 × 26 | Finished | 0.017% | 8,912 / 8,912 | 0 |
| Compact, 76 × 5 | Loop | 0.194% | 8,568 / 8,568 | 473,018 |
| Overview, 84 × 26 | Loop | 0.405% | 9,084 / 9,084 | 2,861,417 |

The test sums Linux scheduler runtime for TokTock's threads. All four runs started and ended with four threads and nine file descriptors. The output counts include control sequences. The terminal emulator's CPU time is outside these measurements. The original dashboard still polls for work and keyboard input at rest. Scans, quota changes and visible countdowns can still produce output.

### Startup, keys and ordinary scans

The test used 100 local synthetic sessions, 1,000 responses, 100,000 tokens, the default 15-second scan interval and no online checks. The dashboard played its entry animation. We measured 11 launches and 44 switches using `1`, `2`, `d` and `?`. We sampled the TokTock process every ten seconds for two minutes at rest.

| Measurement | Linux x64 | Windows x64 under Wine 10 |
|---|---:|---:|
| Median startup in ms and range | 36.26 (35.99–37.49) | 522.40 (453.53–635.15) |
| Median key response in ms and range | 0.81 (0.70–1.88) | 10.33 (3.47–273.14) |
| Keys slower than 100 ms | 0 of 44 | 1 of 44 |
| Average CPU on one core | 0.083% | 0.025% |
| Start / peak / end in KiB | 9,192 / 9,272 / 9,264 RSS | 24,084 / 24,284 / 24,284 working set |

The first `1` under Wine took 273 ms. Waiting 400 ms before the first key in a separate 44-key run still gave one slow first switch at 206.5 ms. With `animate_logo = false` and no wait it took 241.8 ms, also one miss. The delay persisted with motion off. These tests do not identify its cause or predict native Windows performance.

### Repeat these samples

Run from the source root after a release build. The isolated motion measurement needs Linux scheduler statistics and Python with `psutil`, `pexpect` and `pyte`.

```sh
python scripts/motion_check.py target/release/toktock --measure 25
python scripts/measure.py target/release/toktock interactive --repeats 11
python scripts/measure.py target/release/toktock soak --seconds 120 --interval 10 --append 0
```

On Windows run `python packaging/windows/performance.py --repeats 11 --seconds 120 --interval 10` after building the ZIP. Add `--console-bridge` under Wine. For the delayed input check add `--settle-ms 400`.

## Version 0.2.0

The tests ran on 2026-12-20 UTC in Codex Cloud. The Windows x64 GNU executable ran under Wine 10 with a console bridge. The Linux x64 executable ran in a PTY. The same host handled other build and verification work during sampling. The commands below use temporary data.

### Local collection with online checks off

The database held 100 synthetic sessions and 1,000 responses worth 100,000 tokens. The compact TT logo was moving in truecolor. We timed 11 launches and the `1`, `2`, `d` and `?` keys after each launch. Screen times stop at receipt of the target text, before font rendering. CPU and memory cover the TokTock process only, sampled every 10 seconds for two minutes.

| Measurement | Linux x64 | Windows x64 under Wine 10 |
|---|---:|---:|
| Median startup and range in ms | 37.58, 36.00 to 94.38 | 581.46, 530.15 to 791.13 |
| Median key response and range in ms | 0.85, 0.65 to 7.24 | 9.93, 3.79 to 292.34 |
| Keys above the 100 ms target | 0 of 44 | 1 of 44 |
| Idle CPU as a share of one logical core | 0.57% | 0.14% |
| Start, peak and end in KiB | 9,016 / 9,096 / 9,096 RSS | 23,984 / 24,416 / 24,416 working set |

The delayed Wine key was the first `1` after launch. This also occurred in 0.1.2. Results under Wine do not predict native Windows Terminal timing. Linux RSS and Windows working set measure memory in different ways.

```sh
python scripts/measure.py target/release/toktock interactive --repeats 11
python scripts/measure.py target/release/toktock soak --seconds 120 --interval 10 --append 0
```

For Windows, run `python packaging/windows/performance.py --repeats 11 --seconds 120 --interval 10` from the source tree after building the ZIP. Add `--console-bridge` only under Wine.

In a separate first-import recovery run under Wine, we interrupted a 331,216,700-byte fixture after 51 files. The initial loading screen appeared in 611 ms. Help took 291 ms and Settings took 4.7 ms. The next launch skipped the 51 committed files and completed the 1,000-file import at 1,000,000 tokens. Run `python packaging/windows/performance.py --busy --repeats 1` to repeat this test on Windows.

### Monitoring with a synthetic App Server

The [acceptance commands](ACCEPTANCE.md#repeat-the-checks) run the real terminal and SQLite operations. A small native stdio fixture supplies account and usage messages. These measurements exclude real account network latency, the memory cost of the official Codex executable and any additional work the user's profile might require.

In the Linux terminal run with a stalled usage request, help appeared within 67.8 ms including the test's 55 ms settle check. We then observed timeout and automatic recovery. Exit during a stalled request released the child in under 1.8 seconds. The same bound held with a launcher and a hung descendant. A compact monitor can continue collecting when details are closed. The visible countdown changed without a quota request. Sixty-four sparse notifications prompted one extra read. The MCP process issued zero usage requests in a 40-query sequence.

Each longer run kept one connection to the fixture. Multiple reads of the same values left one snapshot in SQLite. We sampled every five seconds. The Linux figures include TokTock and its fixture. The Windows figures cover TokTock alone.

| Run | Refresh interval | Reads | CPU, one core | Memory in KiB, start / peak / end |
|---|---:|---:|---:|---:|
| Linux, 20 min 10 s | 300 s | 5 | 0.260% | 10,540 / 10,688 / 10,604 RSS |
| Windows under Wine, 10 min 10 s | 30 s | 21 | 0.185% | 27,216 / 27,476 / 27,476 working set |

The Linux UI had 14 file descriptors and seven threads at both ends of the run. In a separate Linux terminal we stopped the fixture 24 times, switching between two synthetic users before each reconnection. Each interruption cleared the meter. The correct value returned automatically in 5.092 to 5.195 seconds, including the five-second retry delay. Each fresh fixture supplied a new reset time. SQLite preserved all 25 distinct readings, keeping the 68% and 32% histories separate.

### Comparing the same compact screen

We ran three Linux terminals side by side at 76 × 5 for 181.5 seconds using the same synthetic input as `scripts/quota_terminal.py`. The enabled monitors used a 30-second interval. We sampled each UI and its fixture child every five seconds. The application did not launch a child in the first run. CPU is cumulative process time divided by elapsed time. The readings are short samples under varying cloud load.

| Settings | Reads | CPU, one core | Combined RSS in KiB, start / peak / end | UI file descriptors / threads |
|---|---:|---:|---:|---:|
| Limits off, motion on | 0 | 0.138% | 8,400 / 8,632 / 8,568 | 9 / 4 |
| Limits on, motion on | 7 | 0.138% | 10,380 / 10,424 / 10,424 | 14 / 7 |
| Limits on, motion off | 7 | 0.044% | 10,336 / 10,456 / 10,404 | 14 / 7 |

Each monitor reused its original child. Descriptor and thread counts matched at start and finish. Each enabled monitor stored one snapshot. Real Codex memory use can be substantially different.

### Read-only MCP load

We sent 256 groups of 12 simultaneous queries to a single Linux MCP server, alternating between two previously recorded synthetic users before each group. All 3,072 results matched the active user in 3.55 seconds. Requests shared one identity process and 502 account checks. No usage read occurred. The quota database retained its original SHA-256. Combined resident memory was 9,164 KiB at first sampling and 9,364 KiB at peak and at the end. Disabling checks returned null values on the next call.

## Version 0.1.2 with animation enabled

We measured the compact TT logo in a truecolor terminal on 2026-12-19 UTC. The Linux host in Codex Cloud ran kernel 6.18.64 with five logical CPUs and a four-core quota. Other build and verification jobs used the same host. The Windows x64 GNU build ran under Wine 10. These results describe this particular test environment.

The database held 100 synthetic sessions, 1,000 responses and 100,000 tokens. The tests launched TokTock 11 times and sent `1`, `2`, `d` and `?` after each launch. They measured elapsed time until the requested screen's text arrived. These times exclude the terminal's font rendering. The Wine startup figure includes a console helper. The CPU and memory figures cover only the TokTock process.

| Measurement | Linux x64 | Windows x64 under Wine 10 |
|---|---:|---:|
| Median startup, range in ms | 36.44, 22.17 to 38.47 | 496.88, 442.35 to 651.87 |
| Median screen change, range in ms | 0.78, 0.51 to 3.98 | 8.33, 2.76 to 268.90 |
| Over 100 ms | 0 of 44 | 1 of 44 |
| CPU during 120 seconds idle, one core | 0.350% | 0.267% |
| First and highest samples in KiB | 8,620 and 8,692 RSS | 23,576 and 24,016 working set |

The first `1` key press under Wine took 268.90 ms. The other 43 key presses took at most 17.31 ms. This run did not establish the cause. Both processes stayed below the 1% CPU and 50 MiB memory targets. The idle test ran once per platform with ten-second samples, the normal scan interval and no new events. The Linux result included eight scan timestamps. The Wine test verified that scans continued and checked a single new event after the idle interval.

### Output while idle

We also observed one Linux process in an 84-column, 24-row terminal. To isolate the animation, we raised the scan interval to 3,600 seconds and sampled five successive nine-second windows before the ordinary one-minute refresh. The TT logo produced 64,499 bytes and the pinned TOKTOCK logo produced 487,428 bytes. Each used about 0.03 seconds of process CPU in its window. The unfocused view, **Trend**, and the disabled logo each produced zero bytes. Each used at most 0.01 seconds of CPU, near the counter resolution. Status updates can still occur during longer pauses. The counts include terminal control sequences.

In a separate Linux first-import check, we opened **Help** and **Settings**, then quit after 13 of 1,000 files. Restart skipped the completed files and finished with 10,000 responses and 1,000,000 tokens.

### Reproduce the measurements

Use the release build and the [test setup](ACCEPTANCE.md). The Windows script sets `COLORTERM=truecolor` for the measured process. Omit `--console-bridge` on Windows.

```sh
python scripts/measure.py target/release/toktock interactive --repeats 11
python scripts/measure.py target/release/toktock soak --seconds 120 --interval 10 --append 0
python scripts/measure.py target/release/toktock busy --repeats 1
python scripts/motion_check.py target/release/toktock
python packaging/windows/performance.py --console-bridge --repeats 11 --seconds 120 --interval 10
```

| Tested release executable | SHA-256 |
|---|---|
| Linux x64 | `8f5a5970afdc32ad91d7b149cc68fe050a241721e034b3ede3e9a2d06961f556` |
| Windows x64 GNU | `abb24eac82e1b1ea430f712f792475633f6d66e498019cf18580d299defacf2d` |

## Historical results for 0.1.1

We tested the executables built from the interface change at `ba27875`. The host ran Linux 6.18.64 on an Intel Xeon Platinum 8573C. It exposed five logical CPUs with a quota equivalent to four cores. The Linux and Wine measurements overlapped on a shared host. Other regression tests ran during the idle measurements. Conditions differed between releases, so these results cannot establish a speed improvement.

| 0.1.1 executable | SHA-256 |
|---|---|
| Linux x64 | `b8149fdd7c08efd6eca8e816692ccfde73ab0727256476437d3a3cc6415ec8fe` |
| Windows x64 GNU | `fa0809937c15d8b97818933c7f446f7bef779dbc285974e930b086d1562fbae2` |

### Startup and screen changes

We imported 100 synthetic sessions with 1,000 responses and 100,000 tokens. We launched the program 11 times and pressed `1`, `2`, `d`, and `?` in order on each run. Linux used an 84 × 24 pseudoterminal. The test detected the first model name and the cursor control sequence after the draw. Wine used a 92 × 26 pseudoconsole. Its startup timer ran from the launch of a Windows Python helper until the model name arrived. For key presses, both timers stopped when the terminal received text specific to the new screen. The timings exclude font and display rendering.

| Environment and action | Samples | Minimum | Median | Maximum |
|---|---:|---:|---:|---:|
| Linux startup | 11 | 36.33 ms | 36.96 ms | 159.51 ms |
| Linux key press | 44 | 0.65 ms | 0.83 ms | 4.56 ms |
| Wine startup | 11 | 479.76 ms | 536.08 ms | 654.36 ms |
| Wine key press | 44 | 2.76 ms | 7.34 ms | 232.23 ms |

Only the first `1` after the first Wine launch exceeded 100 ms. The other 43 presses took at most 40.03 ms. We ran six key echo tests in the same pseudoconsole without TokTock. The first key took 199.97 ms there too. The environment introduced latency on its own, so these numbers cannot predict native Windows response times.

### Ten minutes idle

We watched 100 sessions in compact view, sampled every 10 seconds, and appended nothing. CPU use is the app's CPU time divided by elapsed time, with one core equal to 100%. It excludes Wine helpers.

| Environment | Mean CPU | Memory metric | Start | Peak | End |
|---|---:|---|---:|---:|---:|
| Linux | 0.140% | RSS | 8,696 KiB | 8,816 KiB | 8,724 KiB |
| Wine | 0.027% | Working set | 23,744 KiB | 24,408 KiB | 24,408 KiB |

On Linux, the collection timestamp advanced 40 times. Under Wine, we checked the timestamp and the 100,000-token total after the idle period. After one final append, 99 files remained unchanged and the total reached 100,100 tokens.

### Initial import and append

On Linux, we ran each condition five times with 1,000 files and 10,000 responses. We varied the amount of data excluded from aggregation in each file. Each run imported into a fresh database, rescanned unchanged files, then rescanned after appending 348 bytes to one file.

| Synthetic log size | Initial median and range | Unchanged median | One append median |
|---|---:|---:|---:|
| 19,901,700 bytes | 2.61 s (2.57 to 2.81 s) | 31.73 ms | 25.76 ms |
| 331,216,700 bytes | 3.24 s (3.09 to 3.51 s) | 24.71 ms | 24.50 ms |

We also opened help and settings and quit during the first scan of the larger dataset. Across three Linux runs, the loading message arrived in 8.06 to 8.77 ms. The six screen changes took 0.73 to 1.33 ms. After restart, the collector skipped the 13 files already imported and reached 1,000,000 tokens each time.

One Wine run interrupted and resumed an import of the same size. The loading message arrived in 604.62 ms. The first `?` took 271.55 ms, and the next `4` took 7.55 ms. On restart, the collector skipped 65 processed files and reached 1,000,000 tokens.

### Measurement commands for 0.1.1

```sh
python scripts/measure.py target/release/toktock interactive --repeats 11
python scripts/measure.py target/release/toktock volume --repeats 5
python scripts/measure.py target/release/toktock busy --repeats 3
python scripts/measure.py target/release/toktock soak --seconds 600 --interval 10 --append 0
```

Under Wine, we used Windows Python to run `python packaging/windows/performance.py --console-bridge --repeats 11 --seconds 600 --interval 10`. On native Windows, omit `--console-bridge`.

## Historical results for 0.1.0 and development builds

Only the earlier builds below ran for two hours or more. The 0.1.1 idle run lasted ten minutes.

### Test conditions

- The shared cloud host ran Linux 6.18.64 on an Intel Xeon Platinum 8573C. The process had five logical CPUs, a quota equivalent to four cores, and a 16 GiB memory limit.
- We built TokTock 0.1.0 at `d1eb365` with Rust 1.100.1 and `cargo build --release --locked`. The Linux executable had SHA-256 `9bf05cc7c0cfa0914c22048a5577c5c2810ef9abd42213e574ed04bbd7757ec1`. Individual tests identify other builds. The distributed `.sha256` file gives the Windows ZIP checksum.
- The `scripts/bench_data.py` script generated Claude Code histories with one session and 10 responses per file. Each response totaled 100 tokens, with 57 ordinary input tokens, 23 cache reads, 10 writes, and 10 output tokens. We tested unchanged files and a single append.
- The normal scan interval was 15 seconds. Writes used SQLite 3.55.0 with WAL and `synchronous=FULL`. We read newly generated data without clearing the OS page cache. The storage device type and the impact of antivirus software on a user's machine remain unknown.

### Interface latency

We preloaded 100 sessions with 1,000 responses and 100,000 tokens. On each launch in an 84 × 24 pseudoterminal, we pressed `1`, `2`, `d`, and `?` in order.

| Interval | Samples | Minimum | Median | Maximum |
|---|---:|---:|---:|---:|
| Launch to first totals | 11 | 35.962 ms | 37.450 ms | 75.871 ms |
| Key press to new screen | 44 | 0.496 ms | 0.672 ms | 3.413 ms |

The startup timer began just before child process creation. It stopped when the pseudoterminal received the total, model name, and subsequent hide-cursor sequence. For screen changes, timing began just before sending the key and ended after the new screen's identifying text and the same sequence. Display rendering was outside the measurement.

### Importing 1,000 files

We alternated the order of the input sizes across seven runs per condition. To vary file size while holding the response count at 10,000, we added lines without usage. Each run created a new database, imported the files, rescanned them unchanged, then appended one response to the first file and rescanned.

| Input | Operation | Median elapsed | Range | Median CPU time | Peak RSS |
|---|---|---:|---:|---:|---:|
| 18.98 MiB | Initial | 2,829.28 ms | 2,716 to 2,984 ms | 2.322 s | 12,568 KiB |
| 18.98 MiB | Unchanged | 30.06 ms | 24.1 to 47.7 ms | 0.028 s | 10,580 KiB |
| 18.98 MiB | One append | 28.00 ms | 23.1 to 35.0 ms | 0.025 s | 10,940 KiB |
| 315.87 MiB | Initial | 3,252.00 ms | 2,974 to 3,418 ms | 2.704 s | 12,568 KiB |
| 315.87 MiB | Unchanged | 27.29 ms | 21.5 to 37.5 ms | 0.025 s | 10,692 KiB |
| 315.87 MiB | One append | 25.86 ms | 24.7 to 28.4 ms | 0.024 s | 10,960 KiB |

Elapsed time covered the full process lifetime. CPU time combined the child process's user and system time. We sampled `VmHWM` in `/proc/<PID>/status` about every 3 ms and reported the highest observed value. Brief changes near startup or exit may escape sampling.

Peak RSS during import was about 12.3 MiB for both 19,901,700 and 331,216,700 bytes of input. More responses or longer individual lines could change that result.

An unchanged scan parsed 0 new bytes. After one append, 999 files remained unchanged and the parser read 348 new bytes. For the 315.87 MiB case, the collector also checked 331,160 previously read bytes in the changed file. An append to one long file incurs the cost of checking its processed prefix.

We ran `strace -fc` separately. During import, 157,011 calls to `pwrite64` accounted for 50.42% of system call time. There were 1,170 calls to `fsync`. During an unchanged scan, `fcntl` accounted for 37.08% and `statx` for 22.39%. To support recovery, TokTock commits responses and read offsets together per file. The timed runs in the table had tracing disabled.

### Interaction during the first scan

We switched screens, quit, and restarted during the initial import of 1,000 files totaling 315.87 MiB. We launched TokTock without arguments. Once the loading message appeared and the database held at least 10 processed files, we pressed `?`, `4`, and `q` in order. We ran seven trials per environment.

| Environment | Median to loading message | Median to help | Median to settings | Maximum for either key | Files processed before exit |
|---|---:|---:|---:|---:|---:|
| Linux | 7.665 ms | 1.184 ms | 0.841 ms | 3.172 ms | 13 to 17 |
| Windows x64 under Wine 10 | 534.871 ms | 16.280 ms | 7.365 ms | 381.502 ms | 13 to 56 |

The timer started just before process creation or key delivery and stopped when the matching text arrived. Wine startup included the helper that connected input and output. Only the first opening of help under Wine exceeded 100 ms.

At interruption, no completed scan time had been recorded. On restart, every trial skipped exactly the previously processed files and reached 10,000 responses and 1,000,000 tokens.

### Matching records in long Codex sessions

The synthetic input paired a legacy cumulative record with a new record lacking a cumulative position for each response. All responses had identical usage, 100 tokens at one-second intervals. The frequency of this pattern in user logs is unknown.

The earlier implementation checked every candidate with the same usage each time. The revised implementation uses a timestamp index. For a dated legacy record, it searches for exact time matches, then responses within 5 seconds on either side, then undated responses. We alternated the order of builds `854ea2e` and `d1eb365`. The latter also changed time zone data and model lookup.

| Starting responses | Runs per build | Initial median before and after | One append median before and after | Append range after |
|---|---:|---:|---:|---:|
| 5,000 | 9 | 1,070.6 to 292.7 ms | 871.0 to 78.1 ms | 72.2 to 123.4 ms |
| 10,000 | 5 | 3,673.8 to 704.5 ms | 3,079.2 to 160.4 ms | 145.7 to 255.2 ms |

We checked totals and withheld counts on every run. After adding one response to 5,000, both builds reported 500,100 tokens, 5,001 responses, and 5,001 legacy records withheld as possible duplicates. These timings cover `scan`. Key latency has a separate test.

### Idle CPU and memory on Linux

After the first screen appeared with 100 sessions, we sampled process RSS every 15 seconds. A separate `doctor --json` process checked the response count, token count, and last successful scan time. CPU use is the change in app CPU time divided by elapsed time. One full core equals 100%. The measurement excludes the terminal and the separate verification process.

Runs for different versions overlapped. Each used separate launch directories, settings, logs, and databases. Other tests and builds ran concurrently.

| Source | Trial | Mean CPU | Initial RSS | Peak RSS | Final RSS | Final responses |
|---|---|---:|---:|---:|---:|---:|
| `d1eb365` | 2 hours, no appends | 0.089% | 8,952 KiB | 9,192 KiB | 9,088 KiB | 1,000 |
| `d1eb365` | 2 hours, append every minute | 0.087% | 8,964 KiB | 9,876 KiB | 9,336 KiB | 1,119 |
| `8a8287c` | 3 hours, append every 5 minutes | 0.115% | 10,332 KiB | 11,000 KiB | 10,636 KiB | 1,035 |

Each two-hour run yielded 480 observations. Without appends, the total stayed at 100,000 tokens. With 119 appends, the total reached 111,900. The maximum ages of the last successful scan were 15.029 and 15.033 seconds, respectively. Both runs used four threads and 9 to 12 open file descriptors. Every observation matched the expected response and token counts. One run per condition cannot establish whether appends caused the 0.002 percentage point difference in CPU use.

The three-hour run added 35 responses and reached 103,500 tokens. Across 720 observations, the last successful scan was at most 15.005 seconds old. The process used four threads and 9 to 12 open file descriptors.

### Windows executable under Wine

We extracted the Windows x64 executable built from `d1eb365` and ran it in a 92 × 26 Wine 10 pseudoconsole. Its SHA-256 was `18d287730be2ac2d959a0b2de47326da6d789f3d9ed168c915ff63da97dd8e4f`. We preloaded 100 synthetic sessions with 1,000 responses.

| Interval | Samples | Minimum | Median | Maximum |
|---|---:|---:|---:|---:|
| Helper launch to model name | 11 | 457.17 ms | 607.30 ms | 677.41 ms |
| Key press to text identifying the new screen | 44 | 0.57 ms | 7.34 ms | 234.95 ms |

The startup timer included the Windows Python 3.14.11 helper that connected terminal input and output. Only the first `1` after the first launch took more than 100 ms. The remaining 43 key presses took at most 25.83 ms.

On the last run, we returned to compact view and waited two hours. The app averaged 0.008% of one CPU core. We sampled the working set at startup and every 15 seconds for 481 observations. It began at 23,768 KiB, peaked at 24,088 KiB, and ended at 18,300 KiB. The scan timestamp advanced while totals held at 1,000 responses and 100,000 tokens. After one final append and `scan`, 99 files remained unchanged and the total reached 100,100 tokens.

#### Delay on the first key press

In the Wine 10 pseudoconsole, the first key sometimes took over 100 ms. To test whether input timing affected the delay, we launched development build `ffbce92` 19 times per condition. When we pressed the key as soon as the model name appeared, the first launch took 262.4 ms and the other 18 took 10.9 to 22.1 ms. With a 250 ms wait before the key press, the corresponding values were 257.1 ms and 11.9 to 18.7 ms.

We then used `packaging/windows/console_baseline.py` to echo keyboard input in the same environment without TokTock. We ran two groups of six launches. The first key in each group took 241.6 ms and 239.6 ms, respectively. Later launches took at most 19.2 ms. The test environment alone reproduced the initial delay. The measurements cannot isolate TokTock's contribution. Include the first key press in native Windows measurements.

## Reproduce the earlier measurements

The Linux tests used Python 3.12.14, pexpect 4.9.0, and psutil 7.2.2. Only `profile` requires `strace`. Run the commands from the matching source root. They create inputs and a database in a temporary folder and write JSON Lines to stdout. To alternate builds, add `--baseline` and the path to the other executable to the `mixed` command.

```sh
cargo build --release --locked
python scripts/measure.py target/release/toktock interactive --repeats 11
python scripts/measure.py target/release/toktock volume --repeats 7
python scripts/measure.py target/release/toktock busy --repeats 7
python scripts/measure.py target/release/toktock profile
python scripts/measure.py target/release/toktock mixed --responses 5000 --repeats 9
python scripts/measure.py target/release/toktock mixed --responses 10000 --repeats 5
python scripts/measure.py target/release/toktock soak --seconds 900 --interval 15 --append 0
python scripts/measure.py target/release/toktock soak --seconds 7200 --interval 15 --append 0
python scripts/measure.py target/release/toktock soak --seconds 7200 --interval 15 --append 60
python scripts/measure.py target/release/toktock soak --seconds 10800 --interval 15 --append 300
```

On Windows 11, [build the ZIP from source](ACCEPTANCE.md) and run the commands below to measure the extracted executable. The script reads CPU time with `GetProcessTimes` and working set size with `K32GetProcessMemoryInfo`. It sends keys through ConPTY and waits for text that identifies the new screen. Windows working set and Linux RSS use different definitions. Report them separately.

```powershell
python packaging/windows/performance.py --repeats 11 --seconds 7200 --interval 15
python packaging/windows/performance.py --busy --repeats 7
```

Under Wine, add `--console-bridge` to the commands above. For the delayed input comparison, also add `--settle-ms 250`. To measure key echo alone, run `python packaging/windows/console_baseline.py` with the same Windows Python interpreter.

The Windows automation was configured for five launches and a 60-second idle period sampled every 2 seconds. No results from a GitHub Actions Windows runner or a native Windows 11 machine were available for these builds.
