use super::{
    palette::Palette,
    state::{App, Page},
};
use crate::{
    aggregate::{Bucket, Granularity, Group, Row, Totals},
    dashboard::Dashboard,
};
use jiff::{SignedDuration as Duration, Timestamp};
use ratatui::{
    Frame,
    buffer::CellWidth,
    layout::Rect,
    style::{Modifier, Style},
    symbols::border,
    text::{Line, Span},
    widgets::{Block, Paragraph},
};
use unicode_width::{UnicodeWidthChar, UnicodeWidthStr};

const ASCII: border::Set<'static> = border::Set {
    top_left: "+",
    top_right: "+",
    bottom_left: "+",
    bottom_right: "+",
    vertical_left: "|",
    vertical_right: "|",
    horizontal_top: "-",
    horizontal_bottom: "-",
};

type Text = Line<'static>;

mod amount;
mod chart;
mod demand_chart;
mod intro;
pub(super) use intro::Phase;
mod limits;
mod motion;
mod navigation;
mod wordmark;
pub(super) use motion::Motion;

fn clip(s: &str, width: usize) -> String {
    if s.width() <= width {
        return s.to_owned();
    }
    if width == 0 {
        return String::new();
    }
    let mut len = 0;
    let mut result = String::new();
    for ch in s.chars() {
        len += ch.width().unwrap_or_default();
        if len >= width {
            break;
        }
        result.push(ch);
    }
    result.push('~');
    result
}
fn model_label(name: &str, width: usize) -> String {
    if name.width() <= width || width < 4 {
        return clip(name, width);
    }
    let mut tail = "";
    for (i, _) in name.char_indices().rev() {
        if name[i..].width() > (width / 2).min(6) {
            break;
        }
        tail = &name[i..];
    }
    format!("{}{tail}", clip(name, width - tail.width()))
}

fn cell(s: &str, width: usize) -> String {
    let mut value = clip(s, width);
    value.push_str(&" ".repeat(width.saturating_sub(value.width())));
    value
}
fn amount(n: impl Into<i128>, units: &str, places: u8) -> String {
    amount::format(n.into(), units, places)
}
fn text(value: impl Into<String>, style: Style) -> Text {
    Line::styled(value.into(), style)
}
fn pair(label: &str, value: impl Into<String>, p: Palette) -> Text {
    Line::from(vec![
        Span::styled(format!("{label}  "), p.muted),
        Span::styled(value.into(), p.base),
    ])
}
fn short_name(group: Group, name: &str) -> &str {
    match (group, name) {
        (Group::Provider, "claude_code") => "Claude",
        (Group::Provider, "codex") => "Codex",
        (Group::Agent, "root") => "Parent",
        (Group::Agent, "child") => "Child",
        (_, "unknown") => "Unknown",
        (Group::Project, key) => key.get(..10).unwrap_or(key),
        _ => name,
    }
}
fn group_name(group: Group) -> &'static str {
    match group {
        Group::Model => "model",
        Group::Provider => "provider",
        Group::Agent => "agent",
        Group::Project => "project",
    }
}
fn ratio(share: f64) -> String {
    if share > 0. && share < 0.005 {
        "<1%".into()
    } else if share > 0.995 && share < 1. {
        ">99%".into()
    } else {
        format!("{:.0}%", share * 100.)
    }
}
fn mix_rows(d: &Dashboard) -> Vec<(String, f64)> {
    let items = &d.weekly;
    let mut list: Vec<_> = items
        .iter()
        .take(2)
        .map(|r| (short_name(d.selection.by, &r.name).to_owned(), r.share))
        .collect();
    if items.len() > 2 {
        list.push(("Other".into(), items.iter().skip(2).map(|r| r.share).sum()))
    }
    list
}
fn mix(d: &Dashboard, p: Palette, width: usize, height: usize) -> Vec<Text> {
    if height == 0 {
        return Vec::new();
    }
    let rows = mix_rows(d);
    let label = format!("Week / {} ", group_name(d.selection.by));
    if rows.is_empty() {
        return vec![text(
            if d.summary.collection.files == 0 {
                "No data. Press 4 to set up log folders.".into()
            } else {
                format!("{label} No data")
            },
            p.muted,
        )];
    }
    if width < 43 && height >= rows.len() {
        let prefix = if width >= 19 { 6 } else { 0 };
        let room = width.saturating_sub(prefix + 5);
        let name = if room >= 15 { room.min(18) - 5 } else { room };
        return rows
            .iter()
            .enumerate()
            .map(|(i, (key, share))| {
                let tone = p.series[i];
                let mut spans = vec![
                    Span::styled(cell(if i == 0 { "Week" } else { "" }, prefix), p.muted),
                    Span::styled(cell(&model_label(key, name), name), tone),
                ];
                if room > name {
                    spans.push(Span::raw(" "));
                    spans.extend(chart::meter(*share, room - name - 1, p, tone));
                }
                spans.push(Span::styled(
                    format!("{:>5}", ratio(*share)),
                    tone.add_modifier(Modifier::BOLD),
                ));
                Line::from(spans)
            })
            .collect();
    }
    let prefix = if width >= 56 {
        label.as_str()
    } else if width >= 39 {
        "Week "
    } else {
        ""
    };
    let mut parts = vec![Span::styled(prefix.to_owned(), p.muted)];
    let labels: Vec<_> = rows.iter().map(|(_, s)| ratio(*s)).collect();
    let n = rows.len();
    let names: usize = rows.iter().map(|(s, _)| s.width()).sum();
    let fixed = prefix.width() + labels.iter().map(String::len).sum::<usize>() + 3 * n - 2;
    let mut room = width.saturating_sub(fixed);
    let strip = room.saturating_sub(names + 1).min(16);
    if strip >= 6 && rows[0].1 > 0. {
        let symbols = if p.ascii {
            ["#", "=", "."]
        } else if p.base.fg.is_none() {
            ["█", "▓", "▒"]
        } else {
            ["█", "█", "█"]
        };
        let mut share = 0.;
        let mut start = 0;
        for (i, (_, s)) in rows.iter().enumerate() {
            share += s;
            let end = (share * strip as f64).round() as usize;
            parts.push(Span::styled(symbols[i].repeat(end - start), p.series[i]));
            start = end;
        }
        parts.push(Span::raw(" "));
        room -= strip + 1;
    }
    let mut widths = vec![0; n];
    let mut shortest: Vec<_> = (0..n).collect();
    shortest.sort_by_key(|&i| rows[i].0.width());
    for (k, i) in shortest.into_iter().enumerate() {
        widths[i] = rows[i].0.width().min(room / (n - k));
        room -= widths[i];
    }
    for (i, ((name, _), pct)) in rows.into_iter().zip(labels).enumerate() {
        if i > 0 {
            parts.push(Span::raw(if width >= fixed { "  " } else { " " }));
        }
        if widths[i] > 0 {
            parts.push(Span::styled(model_label(&name, widths[i]), p.series[i]));
            parts.push(Span::raw(" "));
        }
        parts.push(Span::styled(pct, p.series[i].add_modifier(Modifier::BOLD)));
    }
    vec![Line::from(parts)]
}

fn column_width(w: usize, n: usize, i: usize) -> usize {
    (w + 1) * (i + 1) / n - (w + 1) * i / n - 1
}

fn cards(
    a: &App,
    d: &Dashboard,
    p: Palette,
    w: usize,
    h: usize,
    compact: bool,
) -> (Vec<Text>, usize) {
    let ui = &a.cfg.ui;
    let metrics: Vec<_> = ui
        .show_metrics
        .iter()
        .filter_map(|key| match key.as_str() {
            "today" => Some(("Today", "D", d.summary.today.total, p.periods[0])),
            "week" => Some(("Week", "W", d.summary.week.total, p.periods[1])),
            "month" => Some(("Month", "M", d.summary.month.total, p.periods[2])),
            _ => None,
        })
        .collect();
    let mut lines = Vec::new();
    let n = metrics.len().max(1);
    let more_space = || (vec![text("Resize", p.secondary)], 0);
    let fit_value = |count, room| {
        let mut value = amount(count, &ui.units, ui.decimal_places);
        if value.width() > room {
            value = amount(count, "si", ui.decimal_places);
        }
        (value.width() <= room).then_some(value)
    };
    let inline = w + 1 >= n * 9;
    if compact && h < n && !inline {
        return more_space();
    }
    let mini = compact
        && h >= 3
        && w >= 56
        && metrics.iter().enumerate().all(|(i, (_, _, count, _))| {
            amount(*count, &ui.units, ui.decimal_places).width()
                <= column_width(w - wordmark::MINI_WIDTH, n, i)
        });
    let w = if mini { w - wordmark::MINI_WIDTH } else { w };
    if compact && w >= n * 14 && h >= 3 {
        let mut labels = Vec::new();
        let mut amounts = Vec::new();
        for (i, (label, _, count, style)) in metrics.iter().enumerate() {
            let width = column_width(w, n, i);
            let Some(value) = fit_value(*count, width) else {
                return more_space();
            };
            if i > 0 {
                labels.push(Span::raw(" "));
                amounts.push(Span::raw(" "));
            }
            let centered = |s: &str| {
                let pad = width.saturating_sub(s.width()) / 2;
                cell(&format!("{}{s}", " ".repeat(pad)), width)
            };
            labels.push(Span::styled(centered(label), *style));
            amounts.push(Span::styled(
                centered(&value),
                style.add_modifier(Modifier::BOLD),
            ));
        }
        lines.extend([Line::from(labels), Line::from(amounts)]);
    } else if (!compact && w >= 14 * n) || (h < n + 1 && inline) {
        let mut parts = Vec::new();
        for (i, (label, short, count, style)) in metrics.into_iter().enumerate() {
            let width = column_width(w, n, i);
            let Some(value) = fit_value(count, width - short.width()) else {
                return more_space();
            };
            let label = if width < 11 || label.width() + 1 + value.width() > width {
                short
            } else {
                label
            };
            let room = width - label.width() - value.width();
            let pad = room.saturating_sub(1) / 2;
            let gap = if room == 0 { "" } else { " " };
            if i > 0 {
                parts.push(Span::raw(" "));
            }
            parts.push(Span::styled(
                cell(&format!("{}{label}{gap}{value}", " ".repeat(pad)), width),
                style.add_modifier(Modifier::BOLD),
            ))
        }
        lines.push(Line::from(parts))
    } else {
        for (label, short, count, style) in metrics {
            let Some(value) = fit_value(count, w - short.width()) else {
                return more_space();
            };
            let (name, end) = if value.width() + label.width() + 3 <= w {
                (format!(" {label} "), " ")
            } else {
                (short.to_owned(), "")
            };
            let gap = w - name.width() - end.len();
            lines.push(Line::from(vec![
                Span::styled(name, style),
                Span::styled(
                    format!("{value:>gap$}{end}"),
                    style.add_modifier(Modifier::BOLD),
                ),
            ]));
        }
    }
    if compact && let Some(index) = ui.show_metrics.iter().position(|m| m == "model_share") {
        let shares = mix(d, p, w, h.saturating_sub(lines.len()));
        let pos = if w >= n * 14 || lines.len() == 1 {
            if index == 0 { 0 } else { lines.len() }
        } else {
            index.min(lines.len())
        };
        lines.splice(pos..pos, shares);
    }
    if mini {
        let mark = wordmark::mini(p);
        let rows = mark.len();
        lines.resize_with(rows, Line::default);
        for (line, mut mark) in lines.iter_mut().zip(mark) {
            mark.spans.append(&mut line.spans);
            *line = mark;
        }
        return (lines, rows);
    }
    (lines, 0)
}

fn rank(
    row: &Row,
    group: Group,
    width: usize,
    p: Palette,
    unit: &str,
    places: u8,
    tone: Style,
) -> Text {
    let name = short_name(group, &row.name);
    let pct = ratio(row.share);
    let value = amount(row.total, unit, places);
    let val_width = if width >= 23 {
        value.width().max(8).min(width - 12)
    } else {
        0
    };
    let name_width = if width >= 35 {
        (width / 3).min(32).min(width - val_width - 6)
    } else {
        width.saturating_sub(val_width + 6)
    };
    let mut parts = vec![Span::styled(
        cell(&model_label(name, name_width), name_width),
        tone,
    )];
    let bar_width = width.saturating_sub(val_width + name_width + 8);
    if bar_width > 0 {
        parts.push(Span::raw(" "));
        parts.extend(chart::meter(row.share, bar_width, p, tone));
    }
    if val_width > 0 {
        parts.push(Span::styled(
            format!(" {:>val_width$}", clip(&value, val_width)),
            p.base,
        ));
    }
    parts.push(Span::styled(
        format!(" {:>4}", pct),
        tone.add_modifier(Modifier::BOLD),
    ));
    Line::from(parts)
}
fn totals(t: Totals, p: Palette, w: usize) -> Vec<Text> {
    let sections = [
        ("Uncached", t.input_uncached),
        ("Cache read", t.cache_read),
        ("Cache write", t.cache_write),
        ("Output", t.output),
        ("incl. reasoning", t.reasoning),
    ];
    let mut lines = Vec::new();
    let mut parts = Vec::new();
    let mut taken = 0;
    for (key, v) in sections {
        let len = key.width() + v.to_string().len() + 1;
        if taken > 0 && taken + len + 2 > w {
            lines.push(Line::from(std::mem::take(&mut parts)));
            taken = 0
        }
        if taken > 0 {
            parts.push(Span::raw("  "));
            taken += 2
        }
        parts.push(Span::styled(format!("{key} "), p.muted));
        parts.push(Span::styled(v.to_string(), p.base));
        taken += len;
    }
    lines.push(Line::from(parts));
    lines
}
fn heading(label: &str, p: Palette, w: usize) -> Text {
    let remaining = w.saturating_sub(label.width() + 2);
    Line::from(vec![
        Span::styled(format!("{label}  "), p.accent),
        Span::styled(if p.ascii { "-" } else { "─" }.repeat(remaining), p.border),
    ])
}
fn overview(
    a: &App,
    d: &Dashboard,
    p: Palette,
    w: usize,
    h: usize,
    now: i64,
    clock_rows: &mut Option<std::ops::Range<usize>>,
) -> (Vec<Text>, usize) {
    let mut lines = Vec::new();
    let banner = w >= wordmark::WIDTH + 4 && h >= wordmark::HEIGHT + 14;
    if banner {
        lines.extend(wordmark::full(p));
    }
    let logo_rows = lines.len();
    lines.extend(cards(a, d, p, w, h, false).0);
    lines.push(text(
        format!("Range {}  |  Left/Right", d.selection.range.label()),
        p.muted,
    ));
    if a.cfg.quota.online() {
        *clock_rows = Some(limits::online_details(a, p, w, now, &mut lines));
    } else {
        lines.push(Line::default());
    }
    let title = format!(
        "Trend  {}  {} tokens",
        d.selection.range.label(),
        amount(d.trend.total, &a.cfg.ui.units, a.cfg.ui.decimal_places)
    );
    let period = period_label(d, true);
    if w >= title.width() + period.width() + 6 {
        let mut label = heading(&title, p, w - period.width() - 2);
        label.push_span(Span::styled(format!("  {period}"), p.muted));
        lines.push(label);
    } else {
        lines.push(heading(&title, p, w));
        if period.width() > w
            && let Some((start, end)) = period.split_once(" - ")
        {
            lines.push(text(start, p.muted));
            lines.push(text(format!("- {end}"), p.muted));
        } else {
            lines.push(text(period, p.muted));
        }
    }
    let stats = breakdown(a, d, p, w);
    let room = h.saturating_sub(lines.len() + stats.len() + 1);
    lines.extend(stats);
    let (month, ticks) = if let Some((month, ticks)) = chart::overview_scale(d, w, p) {
        (month, Some(ticks))
    } else if room >= 3 {
        (None, chart::scale(d, w, p))
    } else {
        (None, None)
    };
    let rows = room
        .saturating_sub(usize::from(month.is_some()) + usize::from(ticks.is_some()))
        .clamp(1, 4);
    lines.extend(month);
    lines.extend(chart::history(&d.series, w, rows, p, None));
    lines.extend(ticks);
    lines.push(Line::default());
    if a.cfg.quota.account_usage {
        lines.push(Line::default());
        limits::account_details(a, p, w, now, &mut lines);
    }
    (lines, logo_rows)
}

#[cfg(windows)]
pub(super) fn overview_rows(a: &App, columns: u16) -> usize {
    let w = usize::from(columns.min(160)).saturating_sub(2);
    let w = if columns >= 34 {
        w.saturating_sub(2)
    } else {
        w
    };
    let p = Palette::with_native_color(&a.cfg.ui, true);
    let mut clock = None;
    let lines = a.data.as_ref().map_or(2, |d| {
        overview(a, d, p, w, 26, Timestamp::now().as_second(), &mut clock)
            .0
            .len()
    });
    // Border, tabs and the optional context line.
    lines + 4
}

fn breakdown(a: &App, d: &Dashboard, p: Palette, w: usize) -> Vec<Text> {
    let t = d.mix;
    let mut lines = if a.page == Page::Models {
        navigation::ranges(a, p, w)
    } else {
        Vec::new()
    };
    lines.push(heading(
        &format!(
            "{} by {}   {} tokens",
            a.scope(),
            group_name(d.selection.by),
            amount(t.total, &a.cfg.ui.units, a.cfg.ui.decimal_places)
        ),
        p,
        w,
    ));
    if d.ranking.is_empty() {
        lines.push(text("No matching usage.", p.muted));
    } else {
        for (i, r) in d.ranking.iter().enumerate() {
            lines.push(rank(
                r,
                d.selection.by,
                w,
                p,
                &a.cfg.ui.units,
                a.cfg.ui.decimal_places,
                p.series[i % p.series.len()],
            ))
        }
    }
    lines.push(Line::default());
    lines.extend(totals(t, p, w));
    lines.push(pair(
        "Events",
        format!("{}   Unknown model {}", t.events, t.unknown_model_events),
        p,
    ));
    if t.turn_model_events > 0 {
        lines.push(pair(
            "Model",
            format!("From turn metadata {}", t.turn_model_events),
            p,
        ));
    }
    lines.push(pair(
        "Quality",
        format!(
            "Confirmed {}   Derived {}   Partial {}   Unknown {}",
            t.confirmed, t.derived, t.partial, t.unknown
        ),
        p,
    ));
    if a.page == Page::Models {
        lines.push(key_hints(
            &[
                ("Left/Right", "Period"),
                ("b", "Group by"),
                ("m", "Model filter"),
            ],
            p,
        ));
        if let Some(r) = d
            .ranking
            .get(a.scroll.min(d.ranking.len().saturating_sub(1)))
        {
            lines.push(pair(
                "Item",
                format!(
                    "{}   {} tokens",
                    r.name,
                    amount(r.total, &a.cfg.ui.units, a.cfg.ui.decimal_places)
                ),
                p,
            ))
        }
    }
    lines
}

fn period_label(d: &Dashboard, overview: bool) -> String {
    let tz = &d.summary.timezone;
    let preset = match d.selection.range {
        crate::dashboard::Range::Preset(i) if overview => crate::config::Ui::RANGES[i],
        _ => "",
    };
    let format = match preset {
        "today" => "%Y/%m/%d %a",
        "24h" => "%m/%d %a %H:%M",
        "month" | "12m" => "%Y/%m",
        "30d" => "%Y/%m/%d",
        _ if d.grain == Granularity::Hour => "%m/%d %H:%M",
        _ => "%Y/%m/%d",
    };
    let unit = match d.grain {
        Granularity::Hour => "Hourly",
        Granularity::Day => "Daily",
        Granularity::Week => "Weekly",
        Granularity::Month => "Monthly",
    };
    let start = tz.local(d.window.start).strftime(format).to_string();
    if matches!(preset, "today" | "month") {
        return format!("{start}  {unit}");
    }
    let end_offset = if preset == "24h" {
        Duration::from_hours(1)
    } else {
        Duration::from_millis(1)
    };
    let end = tz.local(d.window.end - end_offset);
    format!("{start} - {}  {unit}", end.strftime(format))
}

fn activity(a: &App, d: &Dashboard, p: Palette, width: usize) -> Vec<Text> {
    let tz = &d.summary.timezone;
    let days = &d.activity_days;
    let max = days.iter().map(|day| day.total).max().unwrap_or(0);
    let recorded = days.iter().filter(|day| day.events > 0).count();
    let mut lines = vec![
        heading("Local token activity", p, width),
        text(format!("Filter {}", a.filter_name()), p.secondary),
        text(
            format!(
                "Project {}  |  o Cycle",
                d.selection.activity_project.as_deref().unwrap_or("All")
            ),
            p.muted,
        ),
        text(
            format!(
                "{recorded} days with records  |  Peak {} tokens",
                amount(max, &a.cfg.ui.units, a.cfg.ui.decimal_places)
            ),
            p.secondary,
        ),
        text("? No records  0 Zero  1-4 Relative tokens", p.muted),
    ];
    if let Some(peak) = days
        .iter()
        .filter(|day| day.events > 0)
        .max_by_key(|day| day.total)
    {
        lines.push(text(
            format!("Peak day {}", tz.local(peak.start).date()),
            p.muted,
        ));
    }
    let Some(first) = days.first() else {
        return lines;
    };
    let padding = tz
        .local(first.start)
        .date()
        .weekday()
        .to_monday_zero_offset() as usize;
    let weeks = (padding + days.len()).div_ceil(7);
    let columns = width.saturating_sub(4).max(1);
    for start in (0..weeks).step_by(columns) {
        let end = (start + columns).min(weeks);
        let date = |index: usize| tz.local(days[index.min(days.len() - 1)].start).date();
        lines.push(text(
            format!(
                "{} to {}",
                date((start * 7).saturating_sub(padding)),
                date((end * 7).saturating_sub(padding + 1))
            ),
            p.muted,
        ));
        for (offset, weekday) in ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"]
            .into_iter()
            .enumerate()
        {
            let mut line = text(format!("{weekday} "), p.muted);
            for week in start..end {
                let day = (week * 7 + offset)
                    .checked_sub(padding)
                    .and_then(|i| days.get(i));
                let (cell, style) = match day {
                    None => (" ", p.muted),
                    Some(day) if day.events == 0 => ("?", p.muted),
                    Some(day) if day.total == 0 => ("0", p.muted),
                    Some(day) => {
                        let level = ((day.total as i128 * 4).saturating_sub(1)
                            / i128::from(max.max(1))) as usize;
                        (["1", "2", "3", "4"][level], p.series[level])
                    }
                };
                line.push_span(Span::styled(cell, style));
            }
            lines.push(line);
        }
    }
    lines
}

fn trend(a: &App, d: &Dashboard, p: Palette, w: usize, h: usize) -> Vec<Text> {
    let total = d.trend.total;
    let mut lines = navigation::ranges(a, p, w);
    lines.extend([
        heading(
            &format!(
                "Range {}   {} tokens",
                d.selection.range.label(),
                amount(total, &a.cfg.ui.units, a.cfg.ui.decimal_places)
            ),
            p,
            w,
        ),
        text(period_label(d, false), p.muted),
        text(format!("Filter {}", a.filter_name()), p.muted),
    ]);
    let series = &d.series;
    if series.is_empty() {
        return lines;
    }
    let k = a.selected.min(series.len() - 1);
    if h >= 5 {
        let rows = h.saturating_sub(series.len() + 6).clamp(1, 5);
        lines.extend(chart::history(series, w, rows, p, Some(k)));
        if rows > 1 {
            lines.extend(chart::scale(d, w, p));
            lines.push(Line::default());
        }
    }
    let label = |b: &Bucket| {
        d.summary
            .timezone
            .local(b.start)
            .strftime(match d.grain {
                Granularity::Hour => {
                    if w >= 38 {
                        "%m/%d %H:%M %:z"
                    } else {
                        "%H:%M"
                    }
                }
                Granularity::Month => "%Y-%m",
                _ => "%m/%d",
            })
            .to_string()
    };
    let selected = &series[k];
    let selected_line = text(
        format!(
            "> {}  {}  ({} {})",
            label(selected),
            amount(selected.total, &a.cfg.ui.units, a.cfg.ui.decimal_places),
            selected.events,
            if selected.events == 1 {
                "event"
            } else {
                "events"
            }
        ),
        p.selected,
    );
    if h < 3 {
        return lines.into_iter().take(h).collect();
    }
    lines.push(selected_line);
    if h > 7 {
        lines.push(key_hints(
            &[
                ("Up/Down", "Select"),
                ("Left/Right", "Range"),
                ("g", "Interval"),
                ("c", "Dates"),
            ],
            p,
        ));
    }
    let n = h.saturating_sub(lines.len()).min(series.len());
    let start = k.saturating_sub(n / 2).min(series.len() - n);
    let peak = series.iter().map(|b| b.total).max().unwrap_or(0);
    for (j, b) in series[start..start + n].iter().enumerate() {
        let value = amount(b.total, &a.cfg.ui.units, a.cfg.ui.decimal_places);
        let mark = if j + start == k { ">" } else { " " };
        let time = format!("{mark} {} ", label(b));
        let count = value.width().max(8).min(w.saturating_sub(time.width()));
        let size = w.saturating_sub(time.width() + count);
        let chosen = j + start == k;
        let tone = if chosen {
            p.accent
        } else if b.total == peak {
            p.series[1]
        } else {
            p.series[0]
        };
        let [bar, track] = chart::meter(b.total as f64 / peak.max(1) as f64, size, p, tone);
        lines.push(Line::from(vec![
            Span::styled(time, if chosen { p.accent } else { p.muted }),
            bar,
            track,
            Span::styled(
                format!("{value:>count$}"),
                if chosen { p.accent } else { p.base },
            ),
        ]));
    }
    lines
}

fn diagnostics(a: &App, d: &Dashboard, p: Palette, w: usize) -> Vec<Text> {
    let s = &d.summary.collection;
    let i = s.issues;
    let v = &s.stats;
    let tz = &d.summary.timezone;
    let stamp = |t: Option<Timestamp>| {
        t.map_or_else(
            || "Never".to_string(),
            |t| tz.local(t).strftime("%Y-%m-%d %H:%M:%S").to_string(),
        )
    };
    let mode = if a.watching {
        "File changes + polling"
    } else {
        "Polling"
    };
    let mut rows = vec![
        heading("Collection status", p, w),
        pair("Last scan", stamp(s.last_scan_utc), p),
        pair("Last success", stamp(s.last_success_utc), p),
        pair(
            "Monitoring",
            format!("{mode}   {}s", a.cfg.general.refresh_interval_seconds),
            p,
        ),
        pair(
            "Codex",
            format!(
                "Files {}   {}",
                s.codex_files,
                if a.cfg.collectors.codex.enabled {
                    "On"
                } else {
                    "Off"
                }
            ),
            p,
        ),
        pair(
            "Claude Code",
            format!(
                "Files {}   {}",
                s.claude_files,
                if a.cfg.collectors.claude_code.enabled {
                    "On"
                } else {
                    "Off"
                }
            ),
            p,
        ),
        pair(
            "Log folders",
            format!("Found {}   Missing {}", v.folders, v.missing_folders),
            p,
        ),
        pair(
            "Totals",
            format!(
                "Lines {}   Events {}   Tokens {}",
                s.lines,
                s.events,
                amount(s.total_tokens, &a.cfg.ui.units, a.cfg.ui.decimal_places)
            ),
            p,
        ),
        pair(
            "Last scan changes",
            format!(
                "Updated {}   Unchanged {}   Removed {}",
                v.updated_files, v.unchanged_files, v.removed_files
            ),
            p,
        ),
        heading("Possible gaps in usage", p, w),
        pair("Access denied", v.permission_errors.to_string(), p),
        pair(
            "Read errors",
            format!(
                "{}   Changing files {}   Skipped links {}",
                v.read_errors, v.unstable_files, v.skipped_links
            ),
            p,
        ),
        pair(
            "Incomplete files",
            format!("{}   Oversized lines {}", s.pending_files, i.oversized),
            p,
        ),
        pair(
            "Invalid JSON",
            format!(
                "{}   Unsupported lines {}   Unsupported files {}",
                i.invalid_json, i.unsupported, v.unsupported_files
            ),
            p,
        ),
        pair(
            "Missing usage",
            format!("{}   Invalid usage {}", i.missing_usage, i.invalid_usage),
            p,
        ),
        pair(
            "Undated events",
            format!(
                "{}   Excluded tokens {}",
                s.undated_events,
                amount(s.undated_tokens, &a.cfg.ui.units, a.cfg.ui.decimal_places)
            ),
            p,
        ),
        pair(
            "Unknown model",
            format!(
                "{}   Partial events {}",
                s.unknown_model_events, s.partial_events
            ),
            p,
        ),
        pair("Model from turn", s.turn_model_events.to_string(), p),
        pair("Unknown session", s.unknown_session_events.to_string(), p),
        pair(
            "Duplicates removed",
            format!(
                "{}   Replays {}   Conflicts {}",
                s.duplicate_records, i.replayed, s.conflicts
            ),
            p,
        ),
        pair(
            "Counter resets",
            format!(
                "{}   Gaps {}   Excluded tokens {}",
                i.resets,
                i.gaps,
                amount(i.excluded_tokens, &a.cfg.ui.units, a.cfg.ui.decimal_places)
            ),
            p,
        ),
        pair(
            "Possible duplicates",
            format!(
                "{}   Unallocated tokens {}",
                s.ambiguous_records,
                amount(
                    s.unallocated_tokens,
                    &a.cfg.ui.units,
                    a.cfg.ui.decimal_places
                )
            ),
            p,
        ),
        heading("Updates", p, w),
        text(
            a.update.clone().unwrap_or_else(|| {
                if a.cfg.update.auto_download {
                    "Auto-download is on.".into()
                } else {
                    "Auto-download is off.".into()
                }
            }),
            p.base,
        ),
        key_hints(
            &[
                ("r", "Rescan"),
                ("R", "Verify all"),
                ("4", "Edit log folders"),
            ],
            p,
        ),
    ];
    if s.files == 0 {
        rows.insert(1, text("Press 4 to check your log folders.", p.warning));
    }
    if v.retained_files > 0 {
        rows.insert(
            1,
            text(
                format!(
                    "Using previous data for {} missing {}.",
                    v.retained_files,
                    if v.retained_files == 1 {
                        "file"
                    } else {
                        "files"
                    }
                ),
                p.warning,
            ),
        );
    }
    let quota_state = if !a.cfg.quota.enabled {
        "Off. Enable Codex limits in Settings (4).".into()
    } else if a.quota.fetching {
        "Reading limits...".into()
    } else if let Some(msg) = a.quota.message() {
        msg.into()
    } else {
        format!(
            "Every {}s   Keep {} days   l Refresh",
            a.cfg.quota.refresh_interval_seconds, a.cfg.quota.history_days
        )
    };
    rows.insert(1, pair("Codex limits", quota_state, p));
    rows
}

fn help(p: Palette, w: usize) -> Vec<Text> {
    let mut lines = vec![heading("Keyboard shortcuts", p, w)];
    for (key, action) in [
        ("Enter", "Open details / toggle pin"),
        ("Space", "Pin or unpin details"),
        ("Esc", "Return to compact view / cancel edit"),
        ("1  2  3", "Overview / Trend / Breakdown"),
        ("4", "Open settings"),
        ("5", "Codex demand and forecast"),
        ("6", "Activity heatmap"),
        ("o", "Cycle project in Activity"),
        ("d", "Diagnostics and updates"),
        ("Tab", "Next view"),
        ("p", "Switch provider"),
        ("m", "Filter by model"),
        ("b", "Group by model, provider, agent or project"),
        ("0", "Clear filters"),
        (
            "Left/Right",
            "Change Trend range (opens Trend) or Breakdown period",
        ),
        (
            "Up/Down",
            "Select a time interval or scroll with arrows or k/j",
        ),
        ("g", "Change the trend interval"),
        ("c", "Enter start and end dates"),
        ("r / R", "Scan changes / verify all files"),
        ("l", "Refresh enabled Codex account readings"),
        ("7d / 5h", "Codex usage, independent of Week totals"),
        ("Settings", "Tab Move  Enter Edit"),
        ("s", "Save settings"),
        ("q", "Quit"),
    ] {
        lines.push(Line::from(vec![
            Span::styled(cell(key, 11), p.key),
            Span::styled(action, p.secondary),
        ]))
    }
    lines
}

fn compact_status(a: &App, p: Palette, w: usize) -> Text {
    let mut parts = Vec::new();
    if let Some(d) = &a.data {
        let s = &d.summary.collection;
        let stale = s.stale(Timestamp::now(), a.cfg.general.refresh_interval_seconds);
        if w >= 46 && (a.selection.provider.is_some() || a.selection.model.is_some()) {
            parts.push(Span::styled(
                format!(" {} ", clip(&a.filter_name(), (w - 40).min(26))),
                p.secondary,
            ))
        }
        if s.warnings() > 0 || s.files == 0 || stale || a.failure.is_some() {
            let warning = if w < 34 {
                " ! "
            } else if s.files == 0 {
                " ! Sources "
            } else if stale {
                " ! Stale "
            } else {
                " ! d Issues "
            };
            parts.push(Span::styled(warning, p.warning))
        }
        if let Some(t) = s.last_scan_utc {
            let prefix = if w >= 44 { "Scan " } else { "" };
            parts.push(Span::styled(
                format!(
                    " {prefix}{} ",
                    a.cfg.general.timezone.local(t).strftime("%H:%M")
                ),
                p.muted,
            ))
        }
    } else if a.failure.is_some() {
        parts.push(Span::styled(" ! Error ", p.error))
    } else {
        parts.push(Span::styled(" Loading ", p.muted))
    }
    Line::from(parts)
}

fn key_hints(keys: &[(&'static str, &'static str)], p: Palette) -> Text {
    let mut spans = vec![Span::raw(" ")];
    for (i, (key, label)) in keys.iter().enumerate() {
        if i > 0 {
            spans.push(Span::raw("   "));
        }
        spans.push(Span::styled(*key, p.key));
        if !label.is_empty() {
            spans.push(Span::styled(format!(" {label}"), p.secondary));
        }
    }
    spans.push(Span::raw(" "));
    Line::from(spans)
}

const STATUS_PREFIX_WIDTH: usize = 3;

fn context(filter: &str, timezone: &str, emoji: &str, p: Palette, width: usize) -> Text {
    let show_emoji = width >= timezone.width() + STATUS_PREFIX_WIDTH;
    let timezone = clip(timezone, width);
    let status_width = timezone.width() + usize::from(show_emoji) * STATUS_PREFIX_WIDTH;
    let filter = model_label(filter, width.saturating_sub(status_width + 3));
    let gap = width - status_width - filter.width();
    let mut spans = vec![Span::styled(
        format!("{filter}{}", " ".repeat(gap)),
        p.muted,
    )];
    if show_emoji {
        let padding = STATUS_PREFIX_WIDTH - usize::from(emoji.cell_width());
        spans.push(Span::styled(emoji.to_owned(), p.muted));
        spans.push(Span::styled(" ".repeat(padding), p.muted));
    }
    spans.push(Span::styled(timezone, p.muted));
    Line::from(spans)
}

fn hint(a: &App, p: Palette, w: usize) -> Text {
    if a.saving {
        return text(" Saving ", p.secondary);
    }
    if let Some(msg) = &a.notice {
        return text(format!(" {} ", clip(msg, w.saturating_sub(5))), p.warning);
    }
    if let Some(msg) = &a.failure {
        return text(format!(" {} ", clip(msg, w.saturating_sub(5))), p.error);
    }
    if a.dates.is_some() || a.settings.as_ref().is_some_and(|s| s.editing()) {
        return key_hints(
            if w < 15 {
                &[("Enter", "")]
            } else if w < 28 {
                &[("Enter", "Apply")]
            } else {
                &[("Enter", "Apply"), ("Esc", "Cancel")]
            },
            p,
        );
    }
    if a.page == Page::Settings {
        return key_hints(
            if w >= 39 {
                &[("s", "Save"), ("Esc", "Back"), ("q", "Quit")]
            } else {
                &[("s", "Save")]
            },
            p,
        );
    }
    if a.page == Page::Compact {
        if (19..26).contains(&w) {
            return Line::from(vec![
                Span::styled("Enter", p.key),
                Span::styled(if w >= 22 { " Details " } else { " View " }, p.secondary),
                Span::styled("q", p.key),
                Span::styled(" Quit", p.secondary),
            ]);
        }
        return key_hints(
            if w >= 48 {
                &[
                    ("Enter", "Details"),
                    ("4", "Settings"),
                    ("?", "Help"),
                    ("q", "Quit"),
                ]
            } else if w >= 26 {
                &[("Enter", "Details"), ("q", "Quit")]
            } else if w >= 15 {
                &[("Enter", "View")]
            } else {
                &[("Enter", "")]
            },
            p,
        );
    }
    let (status, style) = if a.pinned {
        (" Pinned ", p.accent)
    } else if a.cfg.ui.auto_compact {
        (if w >= 17 { " Auto-collapse " } else { " Auto " }, p.muted)
    } else {
        ("", p.muted)
    };
    let mut line = text(status, style);
    if w >= 30 {
        let hints = if w >= 54 {
            key_hints(
                &[
                    ("Space", if a.pinned { "Unpin" } else { "Pin" }),
                    ("Esc", "Compact"),
                    ("q", "Quit"),
                ],
                p,
            )
        } else {
            key_hints(&[("Esc", "Compact")], p)
        };
        line.spans.extend(hints.spans);
    }
    line
}

fn frame_size(bounds: Rect, compact: bool) -> Rect {
    let mut rect = bounds;
    if compact {
        rect.width = rect.width.min(76);
        rect.height = rect.height.min(if rect.width >= 47 { 5 } else { 8 });
    } else {
        rect.width = rect.width.min(96);
        rect.height = rect.height.min(26);
    }
    rect
}

fn put_line(frame: &mut Frame, area: &mut Rect, line: Text) {
    if area.height == 0 {
        return;
    }
    frame.render_widget(line, Rect { height: 1, ..*area });
    area.y += 1;
    area.height -= 1;
}

pub(super) fn draw(frame: &mut Frame, a: &mut App) -> Option<wordmark::Mark> {
    draw_phase(frame, a, None)
}

pub(super) fn draw_phase(
    frame: &mut Frame,
    a: &mut App,
    phase: Option<intro::Phase>,
) -> Option<wordmark::Mark> {
    let p = if a.desktop_colors {
        Palette::with_native_color(&a.cfg.ui, true)
    } else {
        Palette::new(&a.cfg.ui)
    };
    let compact = a.page == Page::Compact;
    let rect = if a.desktop_colors && !compact {
        Rect {
            width: frame.area().width.min(160),
            height: frame.area().height.min(96),
            ..frame.area()
        }
    } else if a.page == Page::Summary {
        Rect {
            width: frame.area().width.min(96),
            height: frame.area().height.min(96),
            ..frame.area()
        }
    } else {
        frame_size(frame.area(), compact)
    };
    a.area = rect;
    a.quota_target = Rect::default();
    a.countdown_visible = false;
    let now = Timestamp::now().as_second();
    if rect.width < 12 || rect.height < 3 {
        frame.render_widget(Paragraph::new("TokTock\nResize").style(p.base), rect);
        return None;
    }
    let w = rect.width as usize;
    let borders = if p.ascii {
        ASCII
    } else if a.cfg.ui.border == "rounded" {
        border::ROUNDED
    } else {
        border::PLAIN
    };
    let mut title = vec![
        Span::styled(" Tok", p.series[0].add_modifier(Modifier::BOLD)),
        Span::styled("Tock ", p.series[1].add_modifier(Modifier::BOLD)),
    ];
    let mut status = if w >= 21 {
        compact_status(a, p, w)
    } else {
        Line::default()
    };
    if !compact
        && (!a.cfg.quota.online()
            || !matches!(a.page, Page::Summary | Page::Diagnostics | Page::Demand))
        && w >= status.width() + 17
    {
        title.push(Span::styled(
            if p.ascii { "#:. " } else { "▓▒░ " },
            p.border,
        ));
    }
    let mut title = Line::from(title);
    limits::header(a, p, &mut title, &mut status, now);
    let block = Block::bordered()
        .border_set(borders)
        .border_style(p.border)
        .style(p.base)
        .title_top(title)
        .title_top(status.right_aligned())
        .title_bottom(hint(a, p, w).right_aligned());
    let mut area = block.inner(rect);
    frame.render_widget(block, rect);
    if w >= 34 {
        area.x += 1;
        area.width -= 2;
    }
    let width = area.width as usize;
    if !compact && area.height >= 3 {
        let mut menu = navigation::tabs(a.page, p, width);
        if area.height >= 7 && a.settings.is_none() && a.dates.is_none() && a.page != Page::Help {
            let timezone = a.cfg.general.timezone.to_string();
            let emoji = if a.desktop_colors {
                if a.scanning { "*" } else { "" }
            } else {
                a.scan_status_emoji(p.ascii)
            };
            let filter = a.filter_name();
            let remaining = width.saturating_sub(menu.width() + 3);
            let status_width = timezone.width() + STATUS_PREFIX_WIDTH;
            if remaining >= filter.width() + 3 + status_width {
                menu.push_span(Span::raw("   "));
                menu.spans
                    .extend(context(&filter, &timezone, emoji, p, remaining).spans);
                put_line(frame, &mut area, menu);
            } else {
                put_line(frame, &mut area, menu);
                put_line(
                    frame,
                    &mut area,
                    context(&filter, &timezone, emoji, p, width),
                );
            }
        } else {
            put_line(frame, &mut area, menu);
        }
    }
    if let Some(editor) = &a.settings {
        editor.draw(frame, area, p);
        return None;
    }
    if let Some(dates) = &a.dates {
        if area.height >= 2 {
            put_line(
                frame,
                &mut area,
                text("Dates  YYYY-MM-DD..YYYY-MM-DD", p.secondary),
            );
        }
        put_line(frame, &mut area, text(format!("{dates}_"), p.selected));
    }
    let height = area.height as usize;
    let mut clock_rows = None;
    let (mut lines, logo_rows) = match (&a.data, a.page) {
        (_, Page::Trend) if a.trend_account => (limits::account_trend(a, p, width, height), 0),
        (_, Page::Demand) => {
            let lines = limits::demand(a, p, width, now);
            clock_rows = Some(0..lines.len());
            (lines, 0)
        }
        (_, Page::Help) => (help(p, width), 0),
        (None, _) if a.failure.is_some() => (
            vec![
                text("Cannot read usage.", p.error),
                text("r Retry   4 Settings", p.secondary),
            ],
            0,
        ),
        (None, _) => (
            vec![
                text("Loading usage...", p.muted),
                text("4 Settings   ? Help   q Quit", p.secondary),
            ],
            0,
        ),
        (Some(d), _) if d.selection != a.selection && !matches!(a.page, Page::Diagnostics) => (
            vec![
                text(
                    format!(
                        "Range {}  |  {}",
                        a.selection.range.label(),
                        a.filter_name()
                    ),
                    p.secondary,
                ),
                text(
                    if a.failure.is_some() {
                        "Cannot load usage. Press r to retry."
                    } else {
                        "Updating selection..."
                    },
                    p.muted,
                ),
            ],
            0,
        ),
        (Some(d), Page::Compact) => cards(a, d, p, width, height, true),
        (Some(d), Page::Summary) => overview(a, d, p, width, height.min(26), now, &mut clock_rows),
        (Some(d), Page::Activity) => (activity(a, d, p, width), 0),
        (Some(d), Page::Trend) => (trend(a, d, p, width, height), 0),
        (Some(d), Page::Models) => (breakdown(a, d, p, width), 0),
        (Some(d), Page::Diagnostics) => (diagnostics(a, d, p, width), 0),
        (_, Page::Settings) => (Vec::new(), 0),
    };
    if a.page == Page::Trend && !a.trend_account {
        lines.insert(0, text("a App Server daily usage", p.key));
    }
    // A slow first import, changed filter or damaged token index must not hide
    // the independently verified account reading.
    if a.page == Page::Summary && a.cfg.quota.online() && clock_rows.is_none() {
        clock_rows = Some(limits::online_details(a, p, width, now, &mut lines));
        if a.cfg.quota.account_usage {
            limits::account_details(a, p, width, now, &mut lines);
        }
    }
    let intro = if a.page == Page::Summary && logo_rows > 0 {
        phase.filter(|phase| *phase != intro::Phase::Hold)
    } else {
        None
    };
    let mut mark_target = None;
    if let Some(phase) = intro {
        lines.drain(..logo_rows);
        let room = area.width as usize;
        // Keep the small mark clear of both the first body lines and their time labels.
        let fits = room >= wordmark::WIDTH + 4
            && area.height >= 4
            && lines
                .iter()
                .take(2)
                .all(|line| line.to_string().trim_end().width() + 7 <= room);
        let gap = match phase {
            intro::Phase::Transition(t) => ((1.0 - t) * logo_rows as f32).ceil() as usize,
            _ => 0,
        };
        lines.splice(0..0, std::iter::repeat_n(Line::default(), gap));
        if let Some(rows) = &mut clock_rows {
            rows.start = rows.start.saturating_sub(logo_rows) + gap;
            rows.end = rows.end.saturating_sub(logo_rows) + gap;
        }
        if fits && a.scroll == 0 {
            let source = Rect::new(
                area.x + area.width.saturating_sub(wordmark::WIDTH as u16) / 2,
                area.y,
                wordmark::WIDTH as u16,
                wordmark::HEIGHT as u16,
            );
            let destination = Rect::new(area.right() - 5, area.y, 4, 2);
            mark_target = Some((source, destination, phase));
        }
    }
    a.scroll = if compact || a.page == Page::Trend {
        0
    } else {
        a.scroll.min(lines.len().saturating_sub(height))
    };
    a.countdown_visible = clock_rows.is_some_and(|rows| {
        !rows.is_empty() && rows.end > a.scroll && rows.start < a.scroll + height
    }) && [a.quota.weekly, a.quota.short_term]
        .iter()
        .flatten()
        .any(|w| w.resets_at.is_some_and(|s| s > now));
    frame.render_widget(Paragraph::new(lines).scroll((a.scroll as u16, 0)), area);
    if let Some((source, destination, phase)) = mark_target {
        let t = match phase {
            intro::Phase::Transition(t) => t,
            _ => 1.0,
        };
        wordmark::intro(frame.buffer_mut(), source, destination, p, t);
    }
    let ui = &a.cfg.ui;
    let options = ui.logo_animation;
    if intro.is_some()
        || logo_rows == 0
        || a.scroll != 0
        || a.dates.is_some()
        || !ui.animate_logo
        || !options.enabled
        || options.reduced_motion
        || options.renderer == crate::config::LogoRenderer::Existing
    {
        return None;
    }
    wordmark::Mark::new(area, compact, p, options)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Ui;
    use ratatui::{buffer::Buffer, widgets::Widget};

    #[test]
    fn overview_period_labels_use_local_calendar_boundaries() {
        use crate::{
            config::Home,
            dashboard::{Range, Selection},
        };

        let dir = tempfile::tempdir().unwrap();
        let home = Home::at(dir.path().to_owned()).unwrap();
        let mut cfg = home.init().unwrap();
        cfg.general.timezone = "Asia/Tokyo".parse().unwrap();
        let db = crate::db::writer(&home.database(&cfg).unwrap()).unwrap();
        let now = "2026-12-31T21:30:00Z".parse().unwrap();
        for (preset, expected) in [
            ("today", "2027/01/01 Fri  Hourly"),
            ("24h", "12/31 Thu 07:00 - 01/01 Fri 06:00  Hourly"),
            ("month", "2027/01  Daily"),
            ("30d", "2026/12/03 - 2027/01/01  Daily"),
            ("12m", "2026/02 - 2027/01  Monthly"),
        ] {
            let mut selection = Selection::new(&cfg);
            selection.range =
                Range::Preset(Ui::RANGES.iter().position(|&key| key == preset).unwrap());
            let dashboard = Dashboard::read(&db, &cfg, selection, now).unwrap();
            assert_eq!(period_label(&dashboard, true), expected, "{preset}");
            if preset == "24h" {
                assert_eq!(
                    period_label(&dashboard, false),
                    "12/31 07:00 - 01/01 06:59  Hourly"
                );
            }
        }
    }

    #[test]
    fn overview_axis_labels_render_at_narrow_and_wide_widths() {
        use crate::{
            config::Home,
            dashboard::{Range, Selection},
        };

        let dir = tempfile::tempdir().unwrap();
        let home = Home::at(dir.path().to_owned()).unwrap();
        let mut cfg = home.init().unwrap();
        cfg.general.timezone = "Asia/Tokyo".parse().unwrap();
        let db = crate::db::writer(&home.database(&cfg).unwrap()).unwrap();
        let app = App::new(cfg.clone(), false);
        let p = Palette::new(&Ui {
            border: "ascii".into(),
            ..cfg.ui.clone()
        });
        let rollover = "2026-12-31T21:30:00Z";
        for (preset, now, first, last, month) in [
            ("today", rollover, "00:00", "23:00", None),
            ("30d", rollover, "03", "01", Some("2026/12–2027/01")),
            ("12m", rollover, "2026/02", "2027/01", None),
            ("30d", "2027-01-30T06:00:00Z", "01", "30", Some("2027/01")),
            ("month", "2027-01-30T06:00:00Z", "01", "31", Some("2027/01")),
            ("month", "2028-02-15T06:00:00Z", "01", "29", Some("2028/02")),
            (
                "30d",
                "2027-03-01T06:00:00Z",
                "31",
                "01",
                Some("2027/01–2027/03"),
            ),
        ] {
            let now: Timestamp = now.parse().unwrap();
            let mut selection = Selection::new(&cfg);
            selection.range =
                Range::Preset(Ui::RANGES.iter().position(|&key| key == preset).unwrap());
            let dashboard = Dashboard::read(&db, &cfg, selection, now).unwrap();
            for width in [44, 96] {
                let mut clock_rows = None;
                let lines = overview(
                    &app,
                    &dashboard,
                    p,
                    width,
                    26,
                    now.as_second(),
                    &mut clock_rows,
                )
                .0;
                let area = Rect::new(0, 0, width as u16, lines.len() as u16);
                let mut buffer = Buffer::empty(area);
                Paragraph::new(lines).render(area, &mut buffer);
                let screen: Vec<String> = (0..area.height)
                    .map(|y| {
                        (0..area.width)
                            .map(|x| buffer[(x, y)].symbol())
                            .collect::<String>()
                    })
                    .collect();
                let ticks = screen
                    .iter()
                    .position(|line| {
                        let mut labels = line.split_whitespace();
                        labels.next() == Some(first) && labels.next_back() == Some(last)
                    })
                    .unwrap_or_else(|| panic!("{preset} {width}: {screen:?}"));
                let bars = screen[ticks - 1].trim();
                assert!(!bars.is_empty() && bars.chars().all(|c| c == '.' || c == ' '));
                if let Some(month) = month {
                    assert!(screen[..ticks - 1].iter().any(|line| if preset == "month" {
                        line.trim_end().ends_with(&format!("{month}  Daily"))
                    } else {
                        line.trim_end() == month
                    }));
                }
            }
        }
    }

    #[test]
    fn selecting_a_trend_bar_keeps_its_height_and_background() {
        let buckets = [0, 1, 8].map(|total| Bucket {
            start: Timestamp::UNIX_EPOCH,
            end: Timestamp::UNIX_EPOCH,
            total,
            events: total,
        });
        for (theme, border) in [("dark", "rounded"), ("light", "rounded"), ("mono", "ascii")] {
            let p = Palette::new(&Ui {
                theme: theme.into(),
                border: border.into(),
                color: "truecolor".into(),
                ..Ui::default()
            });
            for height in [1, 3, 5] {
                let draw = |selected| {
                    let area = Rect::new(0, 0, 3, height);
                    let mut screen = Buffer::empty(area);
                    Paragraph::new(chart::history(&buckets, 3, height as usize, p, selected))
                        .render(area, &mut screen);
                    screen
                };
                let plain = draw(None);
                for i in 0..buckets.len() {
                    let marked = draw(Some(i));
                    for (bar, original) in marked.content().iter().zip(plain.content()) {
                        assert_eq!(bar.symbol(), original.symbol());
                        assert_eq!(bar.bg, original.bg);
                        assert!(!bar.modifier.contains(Modifier::REVERSED));
                    }
                    let pos = (i as u16, height - 1);
                    assert_ne!(marked[pos].style(), plain[pos].style());
                    assert!(marked[pos].modifier.contains(Modifier::UNDERLINED));
                }
            }
        }
    }
}
