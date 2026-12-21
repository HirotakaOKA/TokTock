"""Verify logo geometry, scheduling and fallbacks on the running program in a PTY."""

import argparse
from contextlib import contextmanager
from math import dist
from pathlib import Path
import tempfile
import time
import tomllib

import pyte

from terminal_check import Console, fixture


@contextmanager
def session(exe, compact=True, theme="dark", depth="truecolor", extra="", size=None, **override):
    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp)
        env = fixture(root)
        env.update(override)
        config = root / "config" / "config.toml"
        config.parent.mkdir()
        view = "compact" if compact else "summary"
        config.write_text(
            f'[general]\nrefresh_interval_seconds=3600\n[ui]\nstart_view="{view}"\n'
            f'theme="{theme}"\ncolor="{depth}"\ncompact_after_seconds=60\n{extra}\n',
            encoding="utf-8",
        )
        width, height = size or ((76, 5) if compact else (84, 26))
        ui = Console(exe, root, env, width=width, height=height)
        try:
            yield ui, config
        finally:
            if ui.child.isalive():
                ui.close()


def frames(events, width, height, compact, *, stable=True):
    """Coalesce split writes, then inspect the actual cells the terminal received."""
    screen = pyte.Screen(width, height)
    stream = pyte.Stream(screen)
    x, y, w, h = (1, 1, 12, 3) if compact else ((min(96, width) - 62) // 2 - 1, 3, 63, 5)
    packets = []
    for time, _, raw in events:
        if packets and time - packets[-1][0] < 0.010:
            packets[-1][1] += raw
        else:
            packets.append([time, raw])
    sequence = []
    for time, chunk in packets:
        stream.feed(chunk)
        body = "\n".join(screen.display)
        # A full dashboard repaint can cross pipe boundaries. During a view
        # transition the previous totals can remain until the footer is written.
        footer = screen.display[min(5 if compact else 26, height) - 1]
        if "Today" not in body or "Month" not in body or "Quit" not in footer:
            continue
        view = tuple(tuple(screen.buffer[j][i] for i in range(width)) for j in range(height))
        logo = tuple(row[x:x + w] for row in view[y:y + h])
        outside = tuple(row[:x] + row[x + w:] if y <= j < y + h else row for j, row in enumerate(view))
        if not sequence:
            anchor, fixed = time, outside
        if stable:
            # The scan time can advance while the app is open.
            assert outside[1:] == fixed[1:], (time, screen.display)
        if not sequence or sequence[-1][1] != logo:
            sequence.append((round((time - anchor) * 1000), logo, view))
    assert sequence
    return sequence


def dots(logo):
    pixels = []
    for row in logo:
        for block in ("▀", "▄"):
            colors = []
            for cell in row:
                assert cell.data in ("█", "▀", "▄", " ")
                colors.append(bytes.fromhex(cell.fg if cell.data in ("█", block) else cell.bg))
            pixels.append(colors)
    return pixels


def analyze(seq, compact):
    """Check the empty leading column, original left stroke and offset shadow separately."""
    count, stride, delay, span = (2, 6, 140, 650) if compact else (7, 9, 90, 750)
    assert len(seq) >= (9 if compact else 17), len(seq)
    assert seq[0][1] == seq[-1][1], "residue after the last pulse"
    samples = [(t, dots(logo)) for t, logo, _ in seq]
    base = samples[0][1]
    bg, shadow = base[0][0], base[1][stride - 1]
    assert bg != shadow
    peaks, dips, shadows = [], [], []
    def peak(values):
        return sum(t * v for (t, _), v in zip(samples, values)) / sum(values)

    for i in range(count):
        left = i * stride
        stroke = [y for y, row in enumerate(base) if row[left + 1] not in (bg, shadow)]
        cast = [(x, y) for y, row in enumerate(base) for x in range(left, left + stride) if row[x] == shadow]
        assert stroke and cast and all(row[left] == bg for row in base)
        # No change in hue can place ink in this previously blank guard column.
        swell = [sum(dist(row[left], bg) for row in pixels) for _, pixels in samples]
        inward = [sum(dist(pixels[y][left + 1], bg) for y in stroke) for _, pixels in samples]
        # A uniform recolor of the entire shadow cannot produce this spread.
        spread = []
        for _, pixels in samples:
            shades = [dist(pixels[y][x], shadow) for x, y in cast]
            spread.append(max(shades) - min(shades))
        assert max(swell) > 15 and min(inward) < inward[0] * 0.90, (i, swell, inward)
        assert max(spread) > 10, (i, spread)
        peaks.append(round(peak(swell)))
        dips.append(samples[inward.index(min(inward))][0])
        shadows.append(round(peak(spread)))
        assert abs(peaks[-1] - (i * delay + span / 3)) < 85, peaks
        assert abs(dips[-1] - (i * delay + 2 * span / 3)) < 100, dips
    assert peaks == sorted(set(peaks)) and dips == sorted(set(dips)), (peaks, dips)
    assert shadows == sorted(set(shadows)), shadows
    print("PASS", "TT" if compact else "TOKTOCK", len(seq), "distinct states, ms",
          "outward centers", peaks, "inward peaks", dips, "shadow centers", shadows)


def still(ui, label, seconds=0.42):
    ui.observe(0.15)
    last = len(ui.events)
    ui.observe(seconds)
    assert ui.child.isalive() and len(ui.events) == last, (label, ui.contents())
    print("PASS", label, "zero idle output")


def check(exe, baseline):
    for theme in ["dark", "light"]:
        for depth in ["truecolor", "256"]:
            for compact in [True, False]:
                with session(exe, compact, theme, depth) as (ui, _):
                    ui.observe(1.06 if compact else 1.62)
                    seq = frames(ui.events, ui.screen.columns, ui.screen.lines, compact)
                    still(ui, theme + " " + depth)
                analyze(seq, compact)
                with session(baseline or exe, compact, theme, depth, "animate_logo=false") as (ui, _):
                    ui.wait("demo-large")
                    fixed = frames(ui.events, ui.screen.columns, ui.screen.lines, compact)
                    assert len(fixed) == 1 and seq[0][1] == fixed[0][1]
    print("PASS start and end match", "previous release" if baseline else "disabled animation")


def boundaries(exe, baseline):
    # At 60 columns the compact model name is abbreviated. The logo still fits.
    for compact, width, height, fps in [
        (True, 60, 5, 20), (False, 70, 23, 30), (False, 71, 25, 20), (False, 97, 27, 30),
    ]:
        custom = (f'[ui.logo_animation]\nfps={fps}\nrenderer="half_block"\n'
                  '[ui.logo_animation.compact]\nscale_amplitude=0.15\n'
                  '[ui.logo_animation.expanded]\nvertical_amplitude=0.8\nshadow_enabled=false')
        with session(exe, compact, extra=custom, size=(width, height)) as (ui, _):
            ui.observe(1.70)
            seq = frames(ui.events, width, height, compact)
            assert len(seq) > 8 and seq[0][1] == seq[-1][1]
            for _, logo, _ in seq:
                dots(logo)
            still(ui, f"bounded motion {width}x{height} at {fps} fps")
        with session(baseline or exe, compact, extra="animate_logo=false", size=(width, height)) as (ui, _):
            ui.wait("Month")
            assert frames(ui.events, width, height, compact)[0][1] == seq[-1][1]


def static_cases(exe):
    for options in [
        dict(theme="mono"), dict(depth="16"), dict(depth="mono"), dict(extra='border="ascii"'),
        dict(NO_COLOR="1"), dict(TERM="dumb"), dict(extra="animate_logo=false"),
        dict(extra="[ui.logo_animation]\nenabled=false"),
        dict(extra="[ui.logo_animation]\nloop=true\nreduced_motion=true"),
        dict(extra='[ui.logo_animation]\nrenderer="existing"'),
        dict(extra="[ui.logo_animation.compact]\nscale_amplitude=0.0\n"
                   "[ui.logo_animation.expanded]\nscale_amplitude=0.0"),
    ]:
        with session(exe, **options) as (ui, _):
            ui.observe(0.55)
            assert "demo-large" in ui.contents()
            assert len(frames(ui.events, 76, 5, True)) == 1, options
            ui.resize(84, 26)
            ui.observe(0.12)
            ui.child.send("\r")
            ui.observe(0.22)
            assert "Overview" in ui.contents()
            still(ui, str(options))
    with session(exe, extra="[ui.logo_animation]\non_start=false") as (ui, _):
        ui.wait("demo-large")
        still(ui, "skip startup")
        ui.resize(84, 26)
        ui.observe(0.2)
        ui.child.send("\x1b[<35;5;2M")
        ui.observe(0.24)
        assert "Overview" in ui.contents()
        active(ui, "hover entry")
        ui.child.send("2")
        ui.wait("Daily")
        still(ui, "trend")
        for key, label in [("3", "Week by model"), ("d", "Collection status"),
                           ("?", "Keyboard shortcuts"), ("4", "Time zone")]:
            ui.key(key, label)
            still(ui, label)


def active(ui, label):
    start = len(ui.events)
    ui.observe(0.30)
    assert len(ui.events) - start >= 3, (label, ui.contents())


def controls(exe):
    with session(exe, extra="[ui.logo_animation]\nloop=true\nfps=30") as (ui, config):
        ui.observe(1.2)
        active(ui, "TT loop")
        ui.child.send("\x1b[O")
        ui.wait("demo-large")
        still(ui, "blur mid-pulse")
        ui.child.send("\x1b[I")
        active(ui, "loop with focus")
        ui.resize(84, 26)
        ui.observe(0.18)
        ui.child.send(" ")
        ui.observe(1.5)
        active(ui, "TOKTOCK loop")
        assert "Pinned" in ui.contents()
        for w, h in [(69, 26), (70, 22), (12, 5)]:
            ui.resize(w, h)
            still(ui, f"no banner at {w}x{h}")
        ui.resize(83, 25)
        ui.observe(0.2)
        active(ui, "restored odd-width banner")
        ui.child.send("\x1b")
        ui.observe(0.20)
        active(ui, "compact return")
        ui.resize(59, 5)
        ui.wait("Today")
        still(ui, "no TT at 59x5")
        ui.resize(76, 5)
        ui.observe(0.16)
        active(ui, "restored compact")
        ui.resize(84, 26)
        ui.observe(0.2)
        ui.child.send("4")
        ui.wait("Time zone")
        ui.key("\x1b[F" + "\x1b[A" * 10, "> Reduce motion")
        ui.key(" s", "Saved")
        ui.wait("demo-large")
        still(ui, "live reduced motion")
        options = tomllib.loads(config.read_text(encoding="utf-8"))["ui"]["logo_animation"]
        assert options["loop"] and options["reduced_motion"] and options["fps"] == 30
        ui.key("\r", "Overview")
        still(ui, "reduced overview")
        ui.key("4\x1b[F" + "\x1b[A" * 11, "> Animate logo")
        ui.key(" s", "Saved")
        assert not tomllib.loads(config.read_text(encoding="utf-8"))["ui"]["animate_logo"]
    print("PASS focus, resize, entry, loop and live settings")


def measure(exe, seconds):
    """Measure the child on Linux. Keep terminal emulation outside its CPU cost."""
    import psutil

    for compact in (True, False):
        for loop in (False, True):
            policy = "[ui.logo_animation]\nloop=true" if loop else ""
            with session(exe, compact, extra=policy) as (ui, _):
                ui.observe(1.75)
                assert "demo-large" in ui.contents()
                proc = psutil.Process(ui.child.pid)
                tasks = Path("/proc", str(proc.pid), "task")

                def sample():
                    cpu_ns = sum(int(f.read_text().split()[0]) for f in tasks.glob("*/schedstat"))
                    assert cpu_ns > 0, "Linux task schedstat is required"
                    return cpu_ns, proc.memory_info().rss // 1024, proc.num_threads(), proc.num_fds()

                ui.events.clear()
                start = time.monotonic()
                before, rss, threads, fds = sample()
                ui.observe(seconds)
                after, final, other_threads, other_fds = sample()
                elapsed = time.monotonic() - start
                size = sum(len(packet.encode()) for _, _, packet in ui.events)
                assert (threads, fds) == (other_threads, other_fds)
                assert bool(size) == loop and ui.child.isalive()
                print("TT" if compact else "TOKTOCK", "loop" if loop else "idle",
                      f"{elapsed:.2f}s, {100 * (after - before) / 1e9 / elapsed:.3f}% core,",
                      f"{rss} to {final} KiB, {threads} threads, {fds} fds, {size} bytes")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("exe", type=Path)
    parser.add_argument("--baseline", type=Path, help="Optional 0.2.0 executable for a resting cell check")
    parser.add_argument("--measure", type=int, choices=range(1, 51), metavar="SECONDS",
                        help="Measure CPU and output in Linux PTYs for 1 to 50 seconds per state")
    args = parser.parse_args()
    app = args.exe.resolve()
    if args.measure:
        measure(app, args.measure)
    else:
        baseline = args.baseline.resolve() if args.baseline else None
        check(app, baseline)
        boundaries(app, baseline)
        static_cases(app)
        controls(app)
