//! Compact and expanded views share the same used percentage and display thresholds.
use super::*;
use crate::quota::{Arrival, Evidence, Forecast, Status, Window};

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
    let weekly = a.cfg.ui.show_weekly_limit;
    let window = if weekly {
        a.quota.weekly
    } else {
        a.quota.short_term
    };
    let used = window.and_then(|window| window.used_percent);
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
        line.push_span(Span::styled(
            if weekly { " Codex 7d " } else { " Codex 5h " },
            p.secondary,
        ));
    } else if room >= 3 {
        line.push_span(Span::styled(
            if weekly { "7d " } else { "5h " },
            p.secondary,
        ));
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
        if !a.cfg.ui.show_weekly_limit && !a.cfg.ui.show_short_term_limit {
            return;
        }
        if room < 17 {
            *status = Line::default();
            room = space.saturating_sub(title.width());
        }
        if room < 13 && (a.cfg.quota.enabled || room < 6) {
            *title = Line::default();
            room = space;
        }
        let second = a.cfg.ui.show_weekly_limit && a.cfg.ui.show_short_term_limit && room >= 24;
        title
            .spans
            .extend(compact(a, p, room.saturating_sub(if second { 7 } else { 0 }), now).spans);
        if second {
            title.push_span(Span::styled(
                format!(
                    "5h {} ",
                    percent(a.quota.short_term.and_then(|w| w.used_percent))
                ),
                p.secondary,
            ));
        }
    } else if a.cfg.quota.online()
        && matches!(a.page, Page::Summary | Page::Diagnostics | Page::Demand)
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
    quota_details(a, p, w, now, true)
}

fn quota_details(a: &App, p: Palette, w: usize, now: i64, all: bool) -> Vec<Text> {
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
    let has_week = v.weekly.and_then(|window| window.used_percent).is_some();
    let has_short = v
        .short_term
        .and_then(|window| window.used_percent)
        .is_some();
    if all || a.cfg.ui.show_weekly_limit {
        if has_short && !has_week {
            lines.push(text(clip("7d UNKNOWN", w), p.muted));
        } else {
            lines.extend(row(a, p, w, "7d", v.weekly.unwrap_or_default(), now));
        }
    }
    if all || a.cfg.ui.show_short_term_limit {
        if has_week && !has_short {
            lines.push(text(clip("5h UNKNOWN", w), p.muted));
        } else if let Some(window) = v.short_term {
            lines.extend(row(a, p, w, "5h", window, now));
        }
    }
    if let Some(message) = v.message() {
        lines.push(text(clip(message, w), p.warning));
    }
    lines
}

fn alert(f: Forecast) -> Option<&'static str> {
    if f.evidence == Evidence::Stale || f.evidence == Evidence::ResetDue {
        Some("Awaiting fresh reading")
    } else if f.used_percent == Some(100) {
        Some("Reported usage at 100%")
    } else if matches!(f.service_arrival, Arrival::BeforeReset(_)) {
        Some("Projected to reach 100%")
    } else if f.cap_reached && f.cap_percent < 100 {
        Some("Voluntary cap reached")
    } else if matches!(f.cap_arrival, Arrival::BeforeReset(_)) {
        Some("Projected to reach cap")
    } else if f.recent_acceleration {
        Some("Recent usage accelerated")
    } else {
        None
    }
}

fn forecast_arrival(a: &App, arrival: Arrival) -> String {
    match arrival {
        Arrival::Unknown => "unknown".into(),
        Arrival::Reached => "reached at last reading".into(),
        Arrival::BeforeReset(t) => stamp(a, Some(t)),
        Arrival::NotBeforeReset => "not before reset".into(),
    }
}

pub(super) fn demand(a: &App, p: Palette, w: usize, now: i64) -> Vec<Text> {
    let cfg = a.cfg.quota;
    let v = &a.quota;
    if !cfg.enabled {
        return vec![text("Enable Codex limits in Settings (4).", p.muted)];
    }
    let mut lines = vec![text("Source  Codex App Server", p.muted)];
    lines.extend(super::demand_chart::wrapped(
        "⠤ observed  ╌ forecast  | now",
        w,
        p,
    ));
    for (name, weekly) in [("7d", true), ("5h", false)] {
        lines.push(text(format!("{name} usage (%)"), p.secondary));
        let chart = v.demand_chart(
            cfg,
            now,
            weekly,
            i64::from(cfg.demand_lookback_minutes) * 60,
            i64::from(cfg.demand_horizon_minutes) * 60,
        );
        #[cfg(windows)]
        let chart_row = lines.len();
        #[cfg(all(windows, test))]
        super::native_record_demand_scan();
        let (chart_lines, model) =
            super::demand_chart::render_with_model(&chart, &a.cfg.general.timezone, w, p);
        lines.extend(chart_lines);
        #[cfg(windows)]
        if let Some(model) = model {
            super::native_demand(chart_row, w, model, p);
        }
        #[cfg(not(windows))]
        let _ = model;
        let reason = match chart.evidence {
            Evidence::Missing => Some("No verified reading"),
            Evidence::Stale => Some("Stale reading"),
            Evidence::ResetUnknown => Some("Reset unconfirmed"),
            Evidence::ResetDue => Some("Reset due"),
            Evidence::InsufficientHistory => Some("Insufficient comparable history"),
            Evidence::Ready if chart.projection.is_none() => {
                Some("At 100% or forecast unavailable")
            }
            Evidence::Ready => None,
        };
        if let Some(reason) = reason {
            lines.push(text(reason, p.muted));
        } else if let Some((_, end)) = chart.projection {
            let reset = if weekly { v.weekly } else { v.short_term }.and_then(|v| v.resets_at);
            let reason = if end.used >= 100.0 {
                "End at 100%"
            } else if reset == Some(end.at) {
                "End at reset"
            } else {
                "End at horizon"
            };
            lines.push(text(reason, p.muted));
        }
    }
    lines.extend(details(a, p, w, now));
    let mut add = |line: String, style| {
        let mut row = String::new();
        for word in line.split_whitespace() {
            if !row.is_empty() && row.width() + 1 + word.width() > w {
                lines.push(text(std::mem::take(&mut row), style));
            }
            if !row.is_empty() {
                row.push(' ');
            }
            row.push_str(word);
        }
        lines.push(text(row, style));
    };
    add(
        "Forecast assumes the measured pace continues.".into(),
        p.muted,
    );
    let windows = [
        ("7d", v.forecast(cfg, now, true)),
        ("5h", v.forecast(cfg, now, false)),
    ];
    let first = |get: fn(Forecast) -> Arrival| {
        windows
            .iter()
            .filter_map(|(name, f)| match get(*f) {
                Arrival::Reached if f.evidence != Evidence::ResetDue => Some((*name, now)),
                Arrival::BeforeReset(t) => Some((*name, t)),
                _ => None,
            })
            .map(|(_, t)| t)
            .min()
    };
    for (label, get) in [
        (
            "Service threshold",
            (|f: Forecast| f.service_arrival) as fn(Forecast) -> Arrival,
        ),
        ("Voluntary threshold", |f: Forecast| f.cap_arrival),
    ] {
        if let Some(at) = first(get) {
            let tied = windows
                .iter()
                .filter(|(_, f)| match get(*f) {
                    Arrival::Reached => at == now && f.evidence != Evidence::ResetDue,
                    Arrival::BeforeReset(t) => t == at,
                    _ => false,
                })
                .map(|(name, _)| *name)
                .collect::<Vec<_>>()
                .join(" and ");
            add(format!("{label} first  {tied}"), p.warning);
        }
    }
    let mut limiting_plan: Option<(&str, f64)> = None;
    let mut plan_incomplete = false;
    for (name, f) in windows {
        let remaining = percent(f.remaining_percent);
        add(
            format!(
                "{name}  {remaining} left  |  cap {}% of 100%",
                f.cap_percent
            ),
            p.secondary,
        );
        if let Some(elapsed) = f.elapsed_seconds {
            add(
                format!("Elapsed {}h {:02}m", elapsed / 3600, elapsed / 60 % 60),
                p.muted,
            );
        }
        if let Some(reason) = alert(f) {
            add(reason.into(), p.warning);
        }
        let reason = match f.evidence {
            Evidence::Missing => "No verified reading",
            Evidence::Stale => "Stale reading",
            Evidence::ResetUnknown => "Reset unconfirmed",
            Evidence::ResetDue => "Reset due",
            Evidence::InsufficientHistory => "Insufficient comparable history",
            Evidence::Ready => "",
        };
        if !reason.is_empty() {
            add(format!("Forecast unavailable  |  {reason}"), p.muted);
        }
        for (label, pace) in [("Short", f.short), ("Medium", f.medium)] {
            if let Some(pace) = pace {
                let minutes = (pace.observed_to - pace.observed_from) / 60;
                add(
                    format!(
                        "{label}  {:.2} pp/h  over {minutes}m to reading",
                        pace.pp_per_hour
                    ),
                    p.base,
                );
            }
        }
        if let Some(safe) = f.safe_pp_per_hour {
            add(
                format!(
                    "Budget {} pp  |  {:.2} pp/h from observed use",
                    f.budget_pp.unwrap_or(0),
                    safe
                ),
                p.base,
            );
        }
        if let Some(projected) = f.projected_used_percent {
            add(
                format!(
                    "At reset  {projected:.1}% used  |  {:.1}% left",
                    100.0 - projected
                ),
                p.base,
            );
            if let Some(reduction) = f.reduction_percent {
                add(format!("Required pace cut  {reduction:.1}%"), p.base);
            }
            if f.sustained_over_pace {
                add("Both measured paces exceed budget".into(), p.warning);
            }
            for (label, arrival) in [("Cap", f.cap_arrival), ("100%", f.service_arrival)] {
                let value = forecast_arrival(a, arrival);
                add(format!("{label}  {value}"), p.base);
            }
        }
        if cfg.adaptive_forecast {
            if let Some(adaptive) = v.adaptive(cfg, now, name == "7d") {
                add("Adaptive scenarios at reset".into(), p.secondary);
                for (label, scenario) in [
                    ("Low", adaptive.low),
                    ("Typical", adaptive.typical),
                    ("High", adaptive.high),
                ] {
                    add(
                        format!("{label}  {:.1}% left", scenario.remaining_percent),
                        p.base,
                    );
                    add(
                        format!(
                            "Cap {}  |  100% {}",
                            forecast_arrival(a, scenario.cap_arrival),
                            forecast_arrival(a, scenario.service_arrival)
                        ),
                        p.muted,
                    );
                }
                if let Some(plan) = adaptive.plan {
                    if plan.spans_reset {
                        plan_incomplete = true;
                        add(
                            "Plan crosses reset. Only the confirmed window is assessed.".into(),
                            p.warning,
                        );
                    }
                    if plan.observed_cap_already_exceeded {
                        add(
                            "Plan cannot recover an already exceeded cap.".into(),
                            p.warning,
                        );
                    }
                    let cut = if plan.observed_cap_already_exceeded {
                        100.0
                    } else {
                        plan.reduction_percent
                    };
                    if cut > 0.0 {
                        limiting_plan = match limiting_plan {
                            Some((old, value)) if value > cut => Some((old, value)),
                            Some((_, value)) if value == cut => Some(("7d and 5h", value)),
                            _ => Some((name, cut)),
                        };
                    }
                    add(
                        format!(
                            "Plan {}m  |  {:.2} pp expected  |  {:.2} pp budget",
                            plan.assessed_seconds / 60,
                            plan.forecast_pp,
                            plan.budget_pp
                        ),
                        p.base,
                    );
                    add(
                        format!(
                            "Allowed {:.2} pp/h  |  Pace cut {:.1}%",
                            plan.average_allowed_pp_per_hour, plan.reduction_percent
                        ),
                        p.base,
                    );
                    for block in plan.blocks {
                        add(
                            format!(
                                "{}  |  {:.2} pp allowed  |  {:.2} pp expected",
                                stamp(a, Some(block.start_unix)),
                                block.allowed_pp,
                                block.expected_pp
                            ),
                            p.muted,
                        );
                    }
                }
            } else {
                plan_incomplete = true;
                add(
                    "Adaptive history insufficient. Using basic forecast.".into(),
                    p.muted,
                );
            }
        }
    }
    if cfg.adaptive_forecast && cfg.plan_minutes > 0 {
        if let Some((window, _)) = limiting_plan {
            add(format!("Plan pressure  {window}"), p.warning);
        } else if !plan_incomplete {
            add(
                "Plan fits both measured budgets at typical pace.".into(),
                p.secondary,
            );
        }
        if plan_incomplete {
            add("Full plan feasibility unknown.".into(), p.warning);
        }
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
    if a.cfg.quota.enabled {
        lines.extend(quota_details(a, p, w, now, false));
        for (name, weekly) in [("7d", true), ("5h", false)] {
            if if weekly {
                !a.cfg.ui.show_weekly_limit
            } else {
                !a.cfg.ui.show_short_term_limit
            } {
                continue;
            }
            if let Some(reason) = alert(a.quota.forecast(a.cfg.quota, now, weekly)) {
                lines.push(text(format!("{name}  {reason}"), p.warning));
            }
        }
        start + 1..lines.len()
    } else {
        start..start
    }
}

pub(super) fn account_details(a: &App, p: Palette, w: usize, now: i64, lines: &mut Vec<Text>) {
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
    let amount = |tokens: Option<u64>| {
        tokens.map_or_else(
            || "--".into(),
            |n| super::amount::format(n.into(), &a.cfg.ui.units, a.cfg.ui.decimal_places),
        )
    };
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
        && let Some(last) = data.days().last()
    {
        line(
            format!("{}  {} tokens", last.start_date, amount(last.tokens)),
            p.secondary,
        );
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

pub(super) fn account_trend(a: &App, p: Palette, w: usize, h: usize) -> Vec<Text> {
    let view = &a.quota.account;
    if !a.cfg.quota.account_usage {
        return vec![text("Enable Codex account usage in Settings.", p.muted)];
    }
    let mut lines = vec![
        text("App Server daily usage  |  a Local", p.accent),
        text("Service dates; timezone unknown", p.muted),
        text("Independent of local tokens", p.muted),
    ];
    let days = view.usage.as_ref().map_or(&[][..], |u| u.days());
    if days.is_empty() {
        lines.push(text("No daily buckets available.", p.muted));
        return lines;
    }
    if let (Some(first), Some(last)) = (days.first(), days.last()) {
        lines.push(text(
            format!("Daily buckets {} to {}", first.start_date, last.start_date),
            p.muted,
        ));
    }
    let k = a.selected.min(days.len() - 1);
    let value = |i: usize| {
        days[i].tokens.map_or_else(
            || "Missing".into(),
            |n| super::amount::format(n.into(), &a.cfg.ui.units, a.cfg.ui.decimal_places),
        )
    };
    let selected = format!("{}  {} tokens", days[k].start_date, value(k));
    if selected.width() > w || h < 6 {
        lines.clear();
        for word in selected.split_whitespace() {
            let width = w.max(1);
            for chunk in word.as_bytes().chunks(width) {
                lines.push(text(
                    String::from_utf8_lossy(chunk).into_owned(),
                    p.selected,
                ));
            }
        }
        lines.push(text("a Local  |  Up/Down", p.muted));
        return lines;
    }
    lines.push(text(selected, p.selected));
    lines.push(text("Up/Down  Select day", p.muted));
    let count = h.saturating_sub(lines.len()).max(1).min(days.len());
    let start = k.saturating_sub(count / 2).min(days.len() - count);
    for (i, day) in days.iter().enumerate().skip(start).take(count) {
        let style = if i == k { p.selected } else { p.secondary };
        let mark = if i == k { ">" } else { " " };
        let row = format!("{mark} {}  {} tokens", day.start_date, value(i));
        if row.width() <= w {
            lines.push(text(row, style));
        } else {
            lines.push(text(format!("{mark} {}", day.start_date), style));
            lines.push(text(format!("  {} tokens", value(i)), style));
        }
    }
    lines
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
        assert!(first.contains("5h UNKNOWN"));
        assert!(render(&a, 1704067201).contains("in 18:29:59"));
        let expired = render(&a, 1704133801);
        assert!(expired.contains("68%") && expired.contains("STALE") && expired.contains("due"));
        a.cfg.general.timezone = "UTC".parse().unwrap();
        assert!(render(&a, 1704067200).contains("Reset 2024-01-01 18:30:00"));
        assert_eq!(a.quota.captured_at, Some(1704067200));
    }

    #[test]
    fn short_window_keeps_its_value_with_unknown_weekly_usage() {
        let mut a = app();
        a.quota.weekly.as_mut().unwrap().used_percent = None;
        a.quota.short_term = Some(Window {
            used_percent: Some(42),
            window_duration_mins: Some(300),
            resets_at: Some(1704074400),
        });
        let palette = Palette::new(&a.cfg.ui);
        let lines = details(&a, palette, 80, 1704067200);
        assert!(lines.iter().any(|line| line.to_string() == "7d UNKNOWN"));
        assert!(
            lines
                .iter()
                .any(|line| line.to_string().starts_with("5h  42%"))
        );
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
    fn account_totals_and_daily_buckets_keep_source_and_missing_values() {
        let mut a = app();
        let now = Timestamp::now().as_second();
        a.cfg.quota.enabled = false;
        a.cfg.quota.account_usage = true;
        a.quota.account.captured_at = Some(now);
        a.quota.account.usage = Some(
            serde_json::from_value(serde_json::json!({
                "summary": {"lifetimeTokens": 314159},
                "dailyUsageBuckets": [
                    {"startDate": "2024-01-01", "tokens": null},
                    {"startDate": "2024-01-02", "tokens": 0},
                    {"startDate": "2024-01-03", "tokens": 2718}
                ]
            }))
            .unwrap(),
        );
        let p = Palette::new(&a.cfg.ui);
        let plain = |lines: Vec<Text>| {
            lines
                .into_iter()
                .map(|line| line.to_string())
                .collect::<Vec<_>>()
                .join("\n")
        };
        let mut totals = Vec::new();
        account_details(&a, p, 76, now, &mut totals);
        let totals = plain(totals);
        assert!(
            totals.contains("Lifetime tokens 314159") && totals.contains("2718 tokens"),
            "{totals}"
        );
        assert!(
            totals.contains("App Server")
                && totals.contains("CLI, Cloud, ChatGPT scope unverified"),
            "{totals}"
        );
        assert!(
            !totals.contains("  0 tokens") && !totals.contains("Missing"),
            "{totals}"
        );
        let trend = plain(account_trend(&a, p, 76, 20));
        assert!(trend.contains("2024-01-01  Missing tokens"), "{trend}");
        assert!(trend.contains("2024-01-02  0 tokens"), "{trend}");
        assert!(trend.contains("2024-01-03  2718 tokens"), "{trend}");
    }

    #[test]
    fn overview_hides_each_window_without_hiding_demand_data() {
        let mut a = app();
        let now = a.quota.captured_at.unwrap();
        let p = Palette::new(&a.cfg.ui);
        a.quota.short_term = Some(Window {
            used_percent: Some(37),
            window_duration_mins: Some(300),
            resets_at: Some(now + 3600),
        });
        let has = |lines: &[Text], prefix: &str| {
            lines
                .iter()
                .any(|line| line.to_string().starts_with(prefix))
        };
        for (weekly, short) in [(true, true), (true, false), (false, true), (false, false)] {
            a.cfg.ui.show_weekly_limit = weekly;
            a.cfg.ui.show_short_term_limit = short;
            let mut lines = Vec::new();
            online_details(&a, p, 76, now, &mut lines);
            assert_eq!(has(&lines, "7d "), weekly);
            assert_eq!(has(&lines, "5h "), short);
            let demand = details(&a, p, 76, now);
            assert!(has(&demand, "7d ") && has(&demand, "5h "));
        }
    }

    #[test]
    fn overview_hides_an_unknown_window_without_hiding_it_in_demand() {
        let mut a = app();
        let now = a.quota.captured_at.unwrap();
        let p = Palette::new(&a.cfg.ui);
        for show_short in [false, true] {
            a.cfg.ui.show_short_term_limit = show_short;
            let mut overview = Vec::new();
            online_details(&a, p, 76, now, &mut overview);
            assert!(overview.iter().any(|line| line.to_string().contains("68%")));
            assert_eq!(
                overview.iter().any(|line| line.to_string() == "5h UNKNOWN"),
                show_short,
            );
            assert!(
                details(&a, p, 76, now)
                    .iter()
                    .any(|line| line.to_string() == "5h UNKNOWN")
            );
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
