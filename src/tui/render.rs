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

mod chart;
mod wordmark;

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
fn amount(n: i64, units: &str) -> String {
    let (base, suffix) = match units {
        "k" => (1000., "K"),
        "m" => (1_000_000., "M"),
        "exact" => return n.to_string(),
        _ if n >= 1_000_000_000 => (1_000_000_000., "B"),
        _ if n >= 1_000_000 => (1_000_000., "M"),
        _ if n >= 1_000 => (1_000., "K"),
        _ => return n.to_string(),
    };
    let v = n as f64 / base;
    let decimals = if v >= 1000. {
        0
    } else if v >= 100. {
        1
    } else {
        2
    };
    let text = format!("{v:.decimals$}");
    let value = if decimals > 0 {
        text.trim_end_matches('0').trim_end_matches('.')
    } else {
        &text
    };
    if value == "0" && n > 0 {
        format!("<0.01{suffix}")
    } else {
        format!("{value}{suffix}")
    }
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
        (Group::Agent, "root") => "親",
        (Group::Agent, "child") => "子",
        (_, "unknown") => "不明",
        (Group::Project, key) => key.get(..10).unwrap_or(key),
        _ => name,
    }
}
fn group_name(group: Group) -> &'static str {
    match group {
        Group::Model => "モデル",
        Group::Provider => "提供元",
        Group::Agent => "親子別",
        Group::Project => "プロジェクト",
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
    let label = format!("今週の{} ", group_name(d.selection.by));
    if rows.is_empty() {
        return vec![text(
            if d.summary.collection.files == 0 {
                "記録なし  4 収集元を設定".into()
            } else {
                format!("{label}記録なし")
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
                    Span::styled(cell(if i == 0 { "今週" } else { "" }, prefix), p.muted),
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
        "週 "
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

fn cards(a: &App, d: &Dashboard, p: Palette, w: usize, h: usize, compact: bool) -> Vec<Text> {
    let ui = &a.cfg.ui;
    let metrics: Vec<_> = ui
        .show_metrics
        .iter()
        .filter_map(|key| match key.as_str() {
            "today" => Some(("今日", "日", d.summary.today.total, p.periods[0])),
            "week" => Some(("今週", "週", d.summary.week.total, p.periods[1])),
            "month" => Some(("今月", "月", d.summary.month.total, p.periods[2])),
            _ => None,
        })
        .collect();
    let mut lines = Vec::new();
    let n = metrics.len().max(1);
    let more_space = || vec![text("枠を広げて", p.secondary)];
    let fit_value = |count, room| {
        let mut value = amount(count, &ui.units);
        if value.width() > room {
            value = amount(count, "auto");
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
            amount(*count, &ui.units).width() <= column_width(w - wordmark::MINI_WIDTH, n, i)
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
            let (name, end) = if value.width() + 7 <= w {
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
        lines.resize_with(3, Line::default);
        for (line, mut mark) in lines.iter_mut().zip(wordmark::mini(p)) {
            mark.spans.append(&mut line.spans);
            *line = mark;
        }
    }
    lines
}

fn rank(row: &Row, group: Group, width: usize, p: Palette, unit: &str, tone: Style) -> Text {
    let name = short_name(group, &row.name);
    let pct = ratio(row.share);
    let value = amount(row.total, unit);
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
        ("通常入力", t.input_uncached),
        ("読取", t.cache_read),
        ("書込", t.cache_write),
        ("出力", t.output),
        ("うち推論", t.reasoning),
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
fn overview(a: &App, d: &Dashboard, p: Palette, w: usize, h: usize) -> Vec<Text> {
    let mut lines = Vec::new();
    let banner = w >= wordmark::WIDTH + 4 && h >= wordmark::HEIGHT + 14;
    if banner {
        lines.extend(wordmark::full(p));
    }
    lines.extend(cards(a, d, p, w, h, false));
    lines.push(Line::default());
    let title = format!(
        "推移   {}   {} tokens",
        d.selection.range.label(),
        amount(d.trend.total, &a.cfg.ui.units)
    );
    let period = period_label(d);
    if w >= title.width() + period.width() + 6 {
        let mut label = heading(&title, p, w - period.width() - 2);
        label.push_span(Span::styled(format!("  {period}"), p.muted));
        lines.push(label);
    } else {
        lines.push(heading(&title, p, w));
        lines.push(text(period, p.muted));
    }
    let stats = breakdown(a, d, p, w);
    let room = h.saturating_sub(lines.len() + stats.len() + 1);
    let ticks = if room >= 3 {
        chart::scale(d, w, p)
    } else {
        None
    };
    let rows = room
        .saturating_sub(usize::from(ticks.is_some()))
        .clamp(1, 4);
    lines.extend(chart::history(&d.series, w, rows, p, None));
    lines.extend(ticks);
    lines.push(Line::default());
    lines.extend(stats);
    lines
}

fn breakdown(a: &App, d: &Dashboard, p: Palette, w: usize) -> Vec<Text> {
    let t = d.mix;
    let mut lines = vec![heading(
        &format!(
            "{}の{}   {} tokens",
            a.scope(),
            group_name(d.selection.by),
            t.total
        ),
        p,
        w,
    )];
    if d.ranking.is_empty() {
        lines.push(text("この条件の記録はありません", p.muted));
    } else {
        for (i, r) in d.ranking.iter().enumerate() {
            lines.push(rank(
                r,
                d.selection.by,
                w,
                p,
                &a.cfg.ui.units,
                p.series[i % p.series.len()],
            ))
        }
    }
    lines.push(Line::default());
    lines.extend(totals(t, p, w));
    lines.push(pair(
        "応答",
        format!("{} 件   モデル不明 {} 件", t.events, t.unknown_model_events),
        p,
    ));
    if t.turn_model_events > 0 {
        lines.push(pair(
            "モデル名",
            format!("ターン指定から {} 件", t.turn_model_events),
            p,
        ));
    }
    lines.push(pair(
        "品質",
        format!(
            "確定 {}   算出 {}   一部 {}   不明 {}",
            t.confirmed, t.derived, t.partial, t.unknown
        ),
        p,
    ));
    if a.page == Page::Models {
        lines.push(key_hints(
            &[("左右", "期間"), ("b", "分類切替"), ("m", "モデル絞込")],
            p,
        ));
        if let Some(r) = d
            .ranking
            .get(a.scroll.min(d.ranking.len().saturating_sub(1)))
        {
            lines.push(pair("項目", format!("{}   {} tokens", r.name, r.total), p))
        }
    }
    lines
}

fn period_label(d: &Dashboard) -> String {
    let tz = &d.summary.timezone;
    let format = if d.grain == Granularity::Hour {
        "%m/%d %H:%M"
    } else {
        "%Y/%m/%d"
    };
    let start = tz.local(d.window.start).strftime(format).to_string();
    let end = tz
        .local(d.window.end - Duration::from_millis(1))
        .strftime(format)
        .to_string();
    let unit = match d.grain {
        Granularity::Hour => "時間別",
        Granularity::Day => "日別",
        Granularity::Week => "週別",
        Granularity::Month => "月別",
    };
    format!("{start} - {end}  {unit}")
}

fn trend(a: &App, d: &Dashboard, p: Palette, w: usize, h: usize) -> Vec<Text> {
    let total = d.trend.total;
    let mut lines = vec![
        heading(
            &format!("{}   {total} tokens", d.selection.range.label()),
            p,
            w,
        ),
        text(period_label(d), p.muted),
    ];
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
            "> {}  {}  ({} 件)",
            label(selected),
            selected.total,
            selected.events
        ),
        p.selected,
    );
    if h < 3 {
        return vec![selected_line];
    }
    lines.push(selected_line);
    if h > 7 {
        lines.push(key_hints(
            &[
                ("上下", "区間"),
                ("左右", "範囲"),
                ("g", "粒度"),
                ("c", "日付指定"),
            ],
            p,
        ));
    }
    let n = h.saturating_sub(lines.len()).min(series.len());
    let start = k.saturating_sub(n / 2).min(series.len() - n);
    let peak = series.iter().map(|b| b.total).max().unwrap_or(0);
    for (j, b) in series[start..start + n].iter().enumerate() {
        let value = amount(b.total, &a.cfg.ui.units);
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
            || "未収集".to_string(),
            |t| tz.local(t).strftime("%Y-%m-%d %H:%M:%S").to_string(),
        )
    };
    let mode = if a.watching {
        "変更通知 + 定期確認"
    } else {
        "定期確認"
    };
    let mut rows = vec![
        heading("収集状態", p, w),
        pair("前回", stamp(s.last_scan_utc), p),
        pair("成功", stamp(s.last_success_utc), p),
        pair(
            "監視",
            format!("{mode}   {}秒", a.cfg.general.refresh_interval_seconds),
            p,
        ),
        pair(
            "Codex",
            format!(
                "{} ファイル  {}",
                s.codex_files,
                if a.cfg.collectors.codex.enabled {
                    "有効"
                } else {
                    "停止"
                }
            ),
            p,
        ),
        pair(
            "Claude Code",
            format!(
                "{} ファイル  {}",
                s.claude_files,
                if a.cfg.collectors.claude_code.enabled {
                    "有効"
                } else {
                    "停止"
                }
            ),
            p,
        ),
        pair(
            "収集元",
            format!("{} フォルダー   未検出 {}", v.folders, v.missing_folders),
            p,
        ),
        pair(
            "対象",
            format!(
                "{} 行   {} 応答   {} tokens",
                s.lines, s.events, s.total_tokens
            ),
            p,
        ),
        pair(
            "前回の差分",
            format!(
                "更新 {}   変更なし {}   削除 {}",
                v.updated_files, v.unchanged_files, v.removed_files
            ),
            p,
        ),
        heading("集計から漏れる可能性", p, w),
        pair("権限不足", v.permission_errors.to_string(), p),
        pair(
            "読取失敗",
            format!(
                "{}   更新中 {}   リンク除外 {}",
                v.read_errors, v.unstable_files, v.skipped_links
            ),
            p,
        ),
        pair(
            "改行待ち",
            format!("{} ファイル   長過ぎる行 {}", s.pending_files, i.oversized),
            p,
        ),
        pair(
            "JSON 破損",
            format!(
                "{}   未対応 {} 行 / {} ファイル",
                i.invalid_json, i.unsupported, v.unsupported_files
            ),
            p,
        ),
        pair(
            "usage 欠落",
            format!("{}   不整合 {}", i.missing_usage, i.invalid_usage),
            p,
        ),
        pair(
            "時刻不明",
            format!("{} 件   {} tokens 除外", s.undated_events, s.undated_tokens),
            p,
        ),
        pair(
            "モデル不明",
            format!(
                "{} 件   一部欠損 {} 件",
                s.unknown_model_events, s.partial_events
            ),
            p,
        ),
        pair(
            "ターン指定のモデル",
            format!("{} 件", s.turn_model_events),
            p,
        ),
        pair(
            "セッション不明",
            format!("{} 件", s.unknown_session_events),
            p,
        ),
        pair(
            "重複除外",
            format!(
                "{}   再送 {}   競合 {}",
                s.duplicate_records, i.replayed, s.conflicts
            ),
            p,
        ),
        pair(
            "累積リセット",
            format!(
                "{}   差分欠損 {} 件 / {} tokens",
                i.resets, i.gaps, i.excluded_tokens
            ),
            p,
        ),
        pair(
            "重複の疑い",
            format!(
                "{} 件 / {} tokens 保留",
                s.ambiguous_records, s.unallocated_tokens
            ),
            p,
        ),
        heading("更新", p, w),
        text(
            a.update.clone().unwrap_or_else(|| {
                if a.cfg.update.auto_download {
                    "自動取得を有効にしています".into()
                } else {
                    "自動取得はオフです".into()
                }
            }),
            p.base,
        ),
        key_hints(
            &[("r", "再収集"), ("R", "全件検査"), ("4", "収集元を編集")],
            p,
        ),
    ];
    if s.files == 0 {
        rows.insert(1, text("4 で収集元を確認してください", p.warning));
    }
    if v.retained_files > 0 {
        rows.insert(
            1,
            text(
                format!("未検出の {} ファイルは前回分を集計中", v.retained_files),
                p.warning,
            ),
        );
    }
    rows
}

fn help(p: Palette, w: usize) -> Vec<Text> {
    let mut lines = vec![heading("キー操作", p, w)];
    for (key, action) in [
        ("Enter", "詳細を開く / 固定する"),
        ("Space", "固定と解除"),
        ("Esc", "閉じる / 編集を取り消す"),
        ("1  2  3", "概況・推移・内訳"),
        ("4", "設定を開く"),
        ("d", "収集状態と更新"),
        ("Tab", "次の画面"),
        ("p", "提供元を切り替える"),
        ("m", "モデルで絞り込む"),
        ("b", "モデル / 提供元 / 親子 / プロジェクト"),
        ("0", "絞り込みを解除"),
        ("左右  [ ]", "期間を切り替える"),
        ("上下  j k", "区間選択 / スクロール"),
        ("g", "推移の粒度を変更"),
        ("c", "開始日と終了日を指定"),
        ("r / R", "差分収集 / 全件検査"),
        ("設定", "Tab で移動、Enter で編集"),
        ("s", "設定を保存"),
        ("q", "終了"),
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
                " ! 収集元 "
            } else if stale {
                " ! 遅延 "
            } else {
                " ! d 診断 "
            };
            parts.push(Span::styled(warning, p.warning))
        }
        if let Some(t) = s.last_scan_utc {
            let prefix = if w >= 44 { "更新 " } else { "" };
            parts.push(Span::styled(
                format!(
                    " {prefix}{} ",
                    a.cfg.general.timezone.local(t).strftime("%H:%M")
                ),
                p.muted,
            ))
        }
    } else if a.failure.is_some() {
        parts.push(Span::styled(" ! エラー ", p.error))
    } else {
        parts.push(Span::styled(" 読込中 ", p.muted))
    }
    Line::from(parts)
}

fn tabs(page: Page, p: Palette, w: usize) -> Text {
    let options = [
        (Page::Summary, "1", "概況"),
        (Page::Trend, "2", "推移"),
        (Page::Models, "3", "内訳"),
        (Page::Settings, "4", "設定"),
        (Page::Diagnostics, "d", "診断"),
        (Page::Help, "?", "操作"),
    ];
    let mut parts = Vec::new();
    for (item, k, label) in options {
        let active = page == item;
        if w < 22 && !active {
            continue;
        }
        if active {
            parts.push(Span::styled(format!("[{k} {label}]"), p.selected));
        } else {
            parts.push(Span::styled(format!(" {k}"), p.key));
            let label = if w >= 48 {
                format!(" {label} ")
            } else {
                " ".into()
            };
            parts.push(Span::styled(label, p.secondary));
        }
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

fn context(a: &App, p: Palette, width: usize) -> Text {
    let tz = a.cfg.general.timezone.to_string();
    let note = if a.pending_query {
        "  集計中"
    } else if a.scanning {
        "  収集中"
    } else {
        ""
    };
    let label = model_label(
        &a.filter_name(),
        width.saturating_sub(tz.width() + note.width() + 3),
    );
    text(format!("{label}   {tz}{note}"), p.muted)
}

fn hint(a: &App, p: Palette, w: usize) -> Text {
    if a.saving {
        return text(" 保存中 ", p.secondary);
    }
    if let Some(msg) = &a.notice {
        return text(format!(" {} ", clip(msg, w.saturating_sub(5))), p.warning);
    }
    if let Some(msg) = &a.failure {
        return text(format!(" {} ", clip(msg, w.saturating_sub(5))), p.error);
    }
    if a.dates.is_some() || a.settings.as_ref().is_some_and(|s| s.editing()) {
        return key_hints(
            if w < 24 {
                &[("Enter", "決定")]
            } else {
                &[("Enter", "決定"), ("Esc", "取消")]
            },
            p,
        );
    }
    if a.page == Page::Settings {
        return key_hints(
            if w >= 39 {
                &[("s", "保存"), ("Esc", "戻る"), ("q", "終了")]
            } else {
                &[("s", "保存")]
            },
            p,
        );
    }
    if a.page == Page::Compact {
        if (19..23).contains(&w) {
            return Line::from(vec![
                Span::styled("Enter", p.key),
                Span::styled(" 詳細 ", p.secondary),
                Span::styled("q", p.key),
                Span::styled(" 終了", p.secondary),
            ]);
        }
        return key_hints(
            if w >= 41 {
                &[
                    ("Enter", "詳細"),
                    ("4", "設定"),
                    ("?", "操作"),
                    ("q", "終了"),
                ]
            } else if w >= 23 {
                &[("Enter", "詳細"), ("q", "終了")]
            } else {
                &[("Enter", "")]
            },
            p,
        );
    }
    let (status, style) = if a.pinned {
        (" 固定中 ", p.accent)
    } else {
        (" 自動縮小 ", p.muted)
    };
    let mut line = text(status, style);
    if w >= 24 {
        let hints = if w >= 54 {
            key_hints(&[("Space", "固定切替"), ("Esc", "縮小"), ("q", "終了")], p)
        } else {
            key_hints(&[("Esc", "縮小")], p)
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

pub fn draw(frame: &mut Frame, a: &mut App) {
    let p = Palette::new(&a.cfg.ui);
    let compact = a.page == Page::Compact;
    let rect = frame_size(frame.area(), compact);
    a.area = rect;
    if rect.width < 12 || rect.height < 3 {
        frame.render_widget(
            Paragraph::new("TokTock\n画面を広げてください").style(p.base),
            rect,
        );
        return;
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
    let status = if w >= 21 {
        compact_status(a, p, w)
    } else {
        Line::default()
    };
    if (!compact || w < 60) && w >= status.width() + 17 {
        title.push(Span::styled(
            if p.ascii { "#:. " } else { "▓▒░ " },
            p.border,
        ));
    }
    let block = Block::bordered()
        .border_set(borders)
        .border_style(p.border)
        .style(p.base)
        .title_top(Line::from(title))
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
        let mut menu = tabs(a.page, p, width);
        if area.height >= 7 && a.settings.is_none() && a.dates.is_none() && a.page != Page::Help {
            let mut info = context(a, p, width);
            let gap = width.saturating_sub(menu.width() + info.width());
            if gap >= 3 {
                menu.push_span(Span::raw(" ".repeat(gap)));
                menu.spans.append(&mut info.spans);
            }
            put_line(frame, &mut area, menu);
            put_line(frame, &mut area, info);
        } else {
            put_line(frame, &mut area, menu);
        }
    }
    if let Some(editor) = &a.settings {
        editor.draw(frame, area, p);
        return;
    }
    if let Some(dates) = &a.dates {
        if area.height >= 2 {
            put_line(
                frame,
                &mut area,
                text("日付  YYYY-MM-DD..YYYY-MM-DD", p.secondary),
            );
        }
        put_line(frame, &mut area, text(format!("{dates}_"), p.selected));
    }
    let height = area.height as usize;
    let lines = match (&a.data, a.page) {
        (_, Page::Help) => help(p, width),
        (None, _) if a.failure.is_some() => vec![
            text("記録を開けません", p.error),
            text("r 再実行   4 設定", p.secondary),
        ],
        (None, _) => vec![
            text("使用量を集計しています", p.muted),
            text("4 設定   ? 操作   q 終了", p.secondary),
        ],
        (Some(d), _) if d.selection != a.selection && !matches!(a.page, Page::Diagnostics) => {
            vec![text(
                if a.failure.is_some() {
                    "集計できません。r で再試行"
                } else {
                    "条件を変更しています"
                },
                p.muted,
            )]
        }
        (Some(d), Page::Compact) => cards(a, d, p, width, height, true),
        (Some(d), Page::Summary) => overview(a, d, p, width, height),
        (Some(d), Page::Trend) => trend(a, d, p, width, height),
        (Some(d), Page::Models) => breakdown(a, d, p, width),
        (Some(d), Page::Diagnostics) => diagnostics(a, d, p, width),
        (_, Page::Settings) => Vec::new(),
    };
    a.scroll = if compact || a.page == Page::Trend {
        0
    } else {
        a.scroll.min(lines.len().saturating_sub(height))
    };
    frame.render_widget(Paragraph::new(lines).scroll((a.scroll as u16, 0)), area);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Ui;
    use ratatui::{buffer::Buffer, widgets::Widget};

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
