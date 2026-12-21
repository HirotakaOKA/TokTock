//! Compact and expanded views share the same used percentage and display thresholds.
use super::*;
use crate::quota::{Status, Window};

fn tone(a: &App, p: Palette, pct: Option<u8>) -> (Style, &'static str) {
    let cfg = a.cfg.quota;
    match pct {
        Some(n) if n >= cfg.critical_percent => (p.error, "!!"),
        Some(n) if n >= cfg.warning_percent => (p.warning, "!"),
        Some(_) => (p.secondary.add_modifier(Modifier::BOLD), ""),
        None => (p.muted, ""),
    }
}

fn bar(line: &mut Text, width: usize, pct: u8, style: Style, p: Palette) {
    let units = if p.ascii { 1 } else { 8 };
    let filled = (width * units * usize::from(pct) + 50) / 100;
    let whole = filled / units;
    let part = filled % units;
    let (solid, track) = if p.ascii { ("#", ".") } else { ("█", "░") };
    line.push_span(Span::styled(solid.repeat(whole), style));
    if part != 0 {
        line.push_span(Span::styled(
            ["", "▏", "▎", "▍", "▌", "▋", "▊", "▉"][part],
            style,
        ));
    }
    line.push_span(Span::styled(
        track.repeat(width - whole - usize::from(part != 0)),
        p.muted,
    ));
}

fn percent(pct: Option<u8>) -> String {
    pct.map_or_else(|| "--".into(), |v| format!("{v}%"))
}

fn compact(a: &App, p: Palette, w: usize, now: i64) -> Text {
    let used = a.quota.weekly.and_then(|window| window.used_percent);
    let (style, mark) = tone(a, p, used);
    let state = if !a.cfg.quota.enabled {
        " OFF"
    } else if used.is_none() {
        if a.quota.fetching { " ..." } else { " UNKNOWN" }
    } else if a.quota.status(a.cfg.quota, now) == Status::Stale {
        " STALE"
    } else {
        ""
    };
    let value = percent(used);
    let mut line = Line::default();
    let room = w.saturating_sub(value.len() + state.len());
    if room >= 14 {
        line.push_span(Span::styled(" Codex 7d ", p.secondary));
    } else if room >= 3 {
        line.push_span(Span::styled("7d ", p.secondary));
    }
    line.push_span(Span::styled(value, style));
    if line.width() + mark.len() + state.len() <= w {
        line.push_span(Span::styled(mark, style));
    }
    if used.is_some() && room >= 32 {
        line.push_span(Span::styled(" used", p.muted));
    }
    if let Some(pct) = used
        && w >= line.width() + state.len() + 5
    {
        line.push_span(" ");
        let n = (w - line.width() - state.len() - 2).min(25);
        bar(&mut line, n, pct, style, p);
    }
    if !state.is_empty() {
        line.push_span(Span::styled(
            state,
            if state == " STALE" {
                p.warning
            } else {
                p.muted
            },
        ));
    }
    if line.width() < w {
        line.push_span(" ")
    }
    line
}

pub(super) fn header(a: &mut App, p: Palette, title: &mut Text, status: &mut Text, now: i64) {
    let space = usize::from(a.area.width.saturating_sub(2));
    let mut room = space.saturating_sub(title.width() + status.width());
    if a.page == Page::Compact {
        if room < 17 {
            *status = Line::default();
            room = space.saturating_sub(title.width());
        }
        if room < 13 && (a.cfg.quota.enabled || room < 6) {
            *title = Line::default();
            room = space;
        }
        title.spans.extend(compact(a, p, room, now).spans);
    } else if a.cfg.quota.online()
        && matches!(a.page, Page::Summary | Page::Diagnostics)
        && room >= 12
    {
        let label = if a.quota.fetching {
            " Reading... "
        } else {
            " l Refresh  "
        };
        if !a.quota.fetching {
            a.quota_target = Rect::new(
                a.area.x + 1 + title.width() as u16,
                a.area.y,
                label.len() as u16,
                1,
            );
        }
        title.push_span(Span::styled(label, p.key));
    }
}

fn countdown(t: i64) -> String {
    if t <= 0 {
        return "due".into();
    }
    let days = if t >= 86400 {
        format!("{}d ", t / 86400)
    } else {
        String::new()
    };
    format!(
        "in {days}{:02}:{:02}:{:02}",
        t / 3600 % 24,
        t / 60 % 60,
        t % 60
    )
}

fn stamp(a: &App, seconds: Option<i64>) -> String {
    seconds
        .and_then(|s| Timestamp::from_second(s).ok())
        .map_or_else(
            || "--".into(),
            |t| {
                a.cfg
                    .general
                    .timezone
                    .local(t)
                    .strftime("%Y-%m-%d %H:%M:%S")
                    .to_string()
            },
        )
}

fn row(a: &App, p: Palette, w: usize, name: &str, window: Window, now: i64) -> Vec<Text> {
    let (style, mark) = tone(a, p, window.used_percent);
    let value = percent(window.used_percent);
    let reset = stamp(a, window.resets_at);
    let left = window
        .remaining_seconds(now)
        .map_or_else(String::new, countdown);
    let mut line = text(format!("{name} {value:>4}{mark:<2}"), style);
    let timing = format!("  Reset {reset}  {left}");
    let inline = w >= 54 && line.width() + timing.width() <= w;
    let tail = if inline {
        timing.width().max(44)
    } else if w >= 25 {
        left.len() + 2
    } else {
        0
    };
    let width = w.saturating_sub(line.width() + tail).min(25);
    if width >= 3
        && let Some(pct) = window.used_percent
    {
        bar(&mut line, width, pct, style, p);
    } else if inline {
        line.push_span(" ".repeat(width));
    }
    if inline {
        line.push_span(Span::styled(timing, p.muted));
        vec![line]
    } else if w >= 25 && line.width() + left.len() + 2 <= w {
        line.push_span(Span::styled(format!("  {left}"), p.secondary));
        vec![line, text(format!("Reset {reset}"), p.muted)]
    } else {
        let (date, clock) = reset.split_once(' ').unwrap_or((&reset, ""));
        let mut rows = vec![line];
        if w >= 16 {
            rows.push(text(format!("Reset {date}"), p.muted));
        } else {
            rows.push(text("Reset", p.muted));
            rows.push(text(date, p.muted));
        }
        if !clock.is_empty() {
            rows.push(text(clock, p.muted));
        }
        if !left.is_empty() {
            if left.len() <= w {
                rows.push(text(left, p.secondary));
            } else if let Some((days, hms)) = left.rsplit_once(' ') {
                rows.push(text(days, p.secondary));
                rows.push(text(hms, p.secondary));
            }
        }
        rows
    }
}

pub(super) fn details(a: &App, p: Palette, w: usize, now: i64) -> Vec<Text> {
    let v = &a.quota;
    let status = match v.status(a.cfg.quota, now) {
        Status::Stale => "STALE",
        Status::Unavailable | Status::Error => "UNKNOWN",
        Status::Available => "",
    };
    let mut lines = vec![text(
        if w >= 12 { "Codex limits" } else { "Codex" },
        p.secondary.add_modifier(Modifier::BOLD),
    )];
    let mut note = |s: &str, style| {
        if s.is_empty() {
            return;
        }
        let last = lines.last_mut().unwrap();
        if last.width() + s.width() + 3 <= w {
            last.push_span(Span::styled(format!("   {s}"), style));
        } else {
            lines.push(text(s, style));
        }
    };
    note(status, p.warning);
    let captured = stamp(a, v.captured_at);
    if w >= 24 {
        note(&format!("Read {captured}"), p.muted);
    } else {
        note("Read", p.muted);
        for part in captured.split_whitespace() {
            note(part, p.muted);
        }
    }
    if v.ordinary_allowed == Some(false) {
        note(
            if w >= 22 {
                "Ordinary usage blocked"
            } else {
                "Blocked"
            },
            p.error,
        );
    } else if v.reached.is_some_and(|r| r != "unknown") {
        note(if w >= 13 { "Limit reached" } else { "Reached" }, p.warning);
    } else if v.ordinary_allowed == Some(true) && w >= 64 {
        note("Ordinary usage allowed", p.muted);
    }
    lines.extend(row(a, p, w, "7d", v.weekly.unwrap_or_default(), now));
    if let Some(window) = v.short_term {
        lines.extend(row(a, p, w, "5h", window, now));
    }
    if let Some(message) = v.message() {
        lines.push(text(clip(message, w), p.warning));
    }
    lines
}

pub(super) fn online_details(
    a: &App,
    p: Palette,
    w: usize,
    now: i64,
    lines: &mut Vec<Text>,
) -> std::ops::Range<usize> {
    let start = lines.len();
    let clock_rows = if a.cfg.quota.enabled {
        lines.extend(details(a, p, w, now));
        start + 1..lines.len()
    } else {
        start..start
    };
    if a.cfg.quota.account_usage {
        account_details(a, p, w, now, lines);
    }
    clock_rows
}

fn account_details(a: &App, p: Palette, w: usize, now: i64, lines: &mut Vec<Text>) {
    let view = &a.quota.account;
    let cfg = a.cfg.quota;
    let state = match view.status(cfg, now) {
        Status::Stale => "  STALE",
        Status::Error => "  ERROR",
        Status::Unavailable if a.quota.fetching => "  READING",
        Status::Unavailable => "  UNKNOWN",
        Status::Available => "",
    };
    let lifetime = view
        .usage
        .as_ref()
        .and_then(|data| data.summary.lifetime_tokens);
    let amount = |tokens: Option<u64>| tokens.map_or_else(|| "--".into(), |n| n.to_string());
    let mut line = |label: String, style| {
        if label.width() <= w {
            lines.push(text(label, style));
        } else {
            let mut part = String::new();
            for word in label.split_whitespace() {
                if !part.is_empty() && part.width() + word.width() + 1 > w {
                    lines.push(text(std::mem::take(&mut part), style));
                }
                if !part.is_empty() {
                    part.push(' ');
                }
                part.push_str(&clip(word, w));
            }
            lines.push(text(part, style));
        }
    };
    line(
        format!("Codex account usage{state}"),
        p.secondary.add_modifier(Modifier::BOLD),
    );
    line(format!("Lifetime tokens {}", amount(lifetime)), p.secondary);
    if let Some(data) = &view.usage
        && let [first, ..] = data.days()
        && let Some(last) = data.days().last()
    {
        line(
            format!("{}  {} tokens", last.start_date, amount(last.tokens)),
            p.secondary,
        );
        if first.start_date != last.start_date {
            line(
                format!("Daily buckets {} to {}", first.start_date, last.start_date),
                p.muted,
            );
        }
    }
    line("App Server / service-reported".into(), p.muted);
    line("CLI, Cloud, ChatGPT scope unverified".into(), p.muted);
    if view.captured_at.is_some() {
        line(format!("Read {}", stamp(a, view.captured_at)), p.muted);
    }
    if let Some(issue) = view.message(cfg) {
        line(issue.into(), p.warning);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Config;

    fn app() -> App {
        let mut cfg = Config::default();
        cfg.quota.enabled = true;
        cfg.ui.color = "mono".into();
        let mut a = App::new(cfg, false);
        a.quota.captured_at = Some(1704067200);
        a.quota.weekly = Some(Window {
            used_percent: Some(68),
            window_duration_mins: Some(10080),
            resets_at: Some(1704133800),
        });
        a
    }

    #[test]
    fn tokyo_resets_use_absolute_instants_and_count_down_without_fetching() {
        let mut a = app();
        let p = Palette::new(&a.cfg.ui);
        let render = |a: &App, t| {
            details(a, p, 80, t)
                .into_iter()
                .map(|line| line.to_string())
                .collect::<Vec<_>>()
                .join("\n")
        };
        let first = render(&a, 1704067200);
        assert!(first.contains("Read 2024-01-01 09:00:00"), "{first}");
        assert!(first.contains("Reset 2024-01-02 03:30:00") && first.contains("in 18:30:00"));
        assert!(!first.contains("5h "));
        assert!(render(&a, 1704067201).contains("in 18:29:59"));
        let expired = render(&a, 1704133801);
        assert!(expired.contains("68%") && expired.contains("STALE") && expired.contains("due"));
        a.cfg.general.timezone = "UTC".parse().unwrap();
        assert!(render(&a, 1704067200).contains("Reset 2024-01-01 18:30:00"));
        assert_eq!(a.quota.captured_at, Some(1704067200));
    }

    #[test]
    fn overview_works_while_the_token_database_is_unavailable() {
        let mut a = app();
        a.page = Page::Summary;
        let now = Timestamp::now().as_second();
        a.quota.captured_at = Some(now - 20);
        a.quota.weekly.as_mut().unwrap().resets_at = Some(now - 5);
        let mut terminal =
            ratatui::Terminal::new(ratatui::backend::TestBackend::new(76, 16)).unwrap();
        for (issue, text) in [
            (None, "Loading usage"),
            (Some("busy".into()), "Cannot read usage"),
        ] {
            a.failure = issue;
            terminal
                .draw(|f| {
                    super::draw(f, &mut a);
                })
                .unwrap();
            let screen = crate::tui::plain(terminal.backend().buffer());
            assert!(screen.contains(text) && screen.contains("68%") && screen.contains("Reset"));
            assert!(screen.contains("STALE") && screen.contains("due"));
        }
    }

    #[test]
    fn fit_widths_keep_exact_percentage_without_conflating_colors_with_permission() {
        let mut a = app();
        a.quota.short_term = Some(Window {
            used_percent: Some(37),
            window_duration_mins: Some(300),
            resets_at: Some(1704074400),
        });
        for ascii in [false, true] {
            if ascii {
                a.cfg.ui.border = "ascii".into();
            }
            let mut p = Palette::new(&a.cfg.ui);
            p.ascii = ascii;
            for pct in [0, 1, 68, 69, 70, 89, 90, 99, 100] {
                a.quota.weekly.as_mut().unwrap().used_percent = Some(pct);
                let glyphs = if pct >= 90 {
                    "!!"
                } else if pct >= 70 {
                    "!"
                } else {
                    ""
                };
                assert_eq!(tone(&a, p, Some(pct)).1, glyphs);
                for width in 10..=96 {
                    for t in [1704067200, 1704133800] {
                        let line = compact(&a, p, width, t);
                        assert!(line.width() <= width, "{width} {line}");
                        let plain = line.to_string();
                        assert!(plain.contains(&format!("{pct}%")) && !plain.contains("37%"));
                        assert_eq!(plain.contains("STALE"), t == 1704133800);
                        assert!(!plain.contains("Reset") && !plain.contains("5h"));
                        assert!(!ascii || plain.is_ascii());
                        for d in details(&a, p, width, t) {
                            assert!(d.width() <= width, "{width} {d}");
                            assert!(!d.to_string().contains("blocked"));
                        }
                    }
                }
            }
            for (pct, count) in [(0, 0), (68, 17), (100, 25)] {
                let mut line = Line::default();
                bar(&mut line, 25, pct, p.secondary, p);
                assert_eq!(line.width(), 25);
                assert_eq!(
                    line.to_string()
                        .matches(if ascii { '#' } else { '█' })
                        .count(),
                    count
                );
            }
        }
    }
}
