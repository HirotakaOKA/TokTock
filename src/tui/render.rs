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
    let label = format!("今週の{}  ", group_name(d.selection.by));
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
        return rows
            .iter()
            .enumerate()
            .map(|(i, (name, s))| {
                let prefix = if width >= 19 {
                    if i == 0 { "今週  " } else { "      " }
                } else {
                    ""
                };
                Line::from(vec![
                    Span::styled(prefix, p.muted),
                    Span::styled(
                        cell(name, width.saturating_sub(prefix.width() + 5)),
                        if i == 0 { p.secondary } else { p.base },
                    ),
                    Span::styled(format!("{:>5}", ratio(*s)), p.base),
                ])
            })
            .collect();
    }
    let prefix = if width >= 56 {
        label
    } else if width >= 39 {
        "週  ".into()
    } else {
        String::new()
    };
    let mut parts = vec![Span::styled(prefix.clone(), p.muted)];
    let room = (width.saturating_sub(prefix.width()) + 2) / rows.len();
    for (i, (name, s)) in rows.into_iter().enumerate() {
        let pct = ratio(s);
        let n = room.saturating_sub(3 + pct.len()).min(name.width());
        if i > 0 {
            parts.push(Span::raw("  "))
        }
        if n > 0 {
            parts.push(Span::styled(
                clip(&name, n),
                if i == 0 { p.secondary } else { p.muted },
            ));
            parts.push(Span::raw(" "));
        }
        parts.push(Span::styled(pct, p.base));
    }
    vec![Line::from(parts)]
}
fn cards(a: &App, d: &Dashboard, p: Palette, w: usize, h: usize, compact: bool) -> Vec<Text> {
    let ui = &a.cfg.ui;
    let metrics: Vec<(&str, i64, Style)> = ui
        .show_metrics
        .iter()
        .filter_map(|key| match key.as_str() {
            "today" => Some(("今日", d.summary.today.total, p.accent)),
            "week" => Some((
                "今週",
                d.summary.week.total,
                p.base.add_modifier(Modifier::BOLD),
            )),
            "month" => Some((
                "今月",
                d.summary.month.total,
                p.base.add_modifier(Modifier::BOLD),
            )),
            _ => None,
        })
        .collect();
    let mut lines = Vec::new();
    let n = metrics.len().max(1);
    if w >= n * 14 && h >= 3 {
        let space = w / n;
        for top in [true, false] {
            let mut parts = Vec::new();
            for (i, (label, count, style)) in metrics.iter().enumerate() {
                let width = space - 2;
                let s = if top {
                    label.to_string()
                } else {
                    amount(*count, &ui.units)
                };
                let content = if !top && s.width() > width {
                    amount(*count, "auto")
                } else {
                    s
                };
                parts.push(Span::styled(
                    cell(&content, width),
                    if top { p.muted } else { *style },
                ));
                if i + 1 < n {
                    parts.push(Span::styled(if p.ascii { "| " } else { "│ " }, p.border))
                }
            }
            lines.push(Line::from(parts))
        }
    } else if (h < n + 1 && w >= n * 9) || h <= 1 {
        let width = w / n;
        let mut parts = Vec::new();
        for (label, count, style) in metrics {
            let short = if width < 11 {
                &label[label.len() - 3..]
            } else {
                label
            };
            let val = amount(count, "auto");
            parts.push(Span::styled(cell(&format!("{short} {val}"), width), style))
        }
        lines.push(Line::from(parts))
    } else {
        for (label, count, style) in metrics {
            let mut value = amount(count, &ui.units);
            if value.width() + 6 > w {
                value = amount(count, "auto")
            }
            lines.push(Line::from(vec![
                Span::styled(cell(label, 6), p.muted),
                Span::styled(value, style),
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
    lines
}

fn bar(v: i64, max: i64, width: usize, p: Palette) -> Span<'static> {
    let n = if v == 0 || max == 0 || width == 0 {
        0
    } else {
        ((v as f64 / max as f64 * width as f64).round() as usize).clamp(1, width)
    };
    Span::styled(
        format!(
            "{}{}",
            if p.ascii { "#" } else { "█" }.repeat(n),
            " ".repeat(width - n)
        ),
        p.secondary,
    )
}

fn spark(buckets: &[Bucket], width: usize, p: Palette, selected: Option<usize>) -> Text {
    let n = width.min(buckets.len());
    if n == 0 {
        return Line::default();
    }
    let vals: Vec<i64> = (0..n)
        .map(|i| {
            buckets[i * buckets.len() / n..(i + 1) * buckets.len() / n]
                .iter()
                .map(|b| b.total)
                .sum()
        })
        .collect();
    let max = vals.iter().copied().max().unwrap_or(0).max(1);
    let levels: Vec<_> = if p.ascii {
        ".:-=+*#%@"
    } else {
        "·▁▂▃▄▅▆▇█"
    }
    .chars()
    .collect();
    let mut parts = Vec::new();
    for (i, v) in vals.into_iter().enumerate() {
        let index = if v == 0 {
            0
        } else {
            ((v as f64 / max as f64 * 8.).ceil() as usize).clamp(1, 8)
        };
        let chosen =
            selected.is_some_and(|k| k >= i * buckets.len() / n && k < (i + 1) * buckets.len() / n);
        let glyph = levels[index].to_string();
        let count = (width / n).clamp(1, 5);
        let symbols = if count > 1 {
            format!("{} ", glyph.repeat(count - 1))
        } else {
            glyph
        };
        parts.push(Span::styled(
            symbols,
            if chosen {
                p.accent.add_modifier(Modifier::UNDERLINED)
            } else if index == 0 {
                p.muted
            } else {
                p.secondary
            },
        ));
    }
    Line::from(parts)
}
fn rank(row: &Row, group: Group, width: usize, p: Palette, unit: &str) -> Text {
    let name = short_name(group, &row.name);
    let pct = ratio(row.share);
    let value = amount(row.total, unit);
    let val_width = if width >= 23 {
        value.width().max(8).min(width / 3)
    } else {
        0
    };
    let name_width = if width >= 35 {
        (width / 3).min(32)
    } else {
        width.saturating_sub(val_width + 6)
    };
    let mut parts = vec![Span::styled(cell(name, name_width), p.base)];
    let bar_width = width.saturating_sub(val_width + name_width + 8);
    if bar_width > 0 {
        parts.push(Span::raw(" "));
        parts.push(bar(
            (row.share * 1_000_000.).round() as i64,
            1_000_000,
            bar_width,
            p,
        ));
    }
    if val_width > 0 {
        parts.push(Span::styled(
            format!(" {:>val_width$}", clip(&value, val_width)),
            p.base,
        ));
    }
    parts.push(Span::styled(format!(" {:>4}", pct), p.accent));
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
fn overview(a: &App, d: &Dashboard, p: Palette, w: usize) -> Vec<Text> {
    let mut lines = cards(a, d, p, w, 8, false);
    lines.push(Line::default());
    lines.push(heading(
        &format!(
            "推移   {}   {} tokens",
            d.selection.range.label(),
            amount(d.trend.total, &a.cfg.ui.units)
        ),
        p,
        w,
    ));
    lines.push(spark(&d.series, w, p, None));
    lines.push(text(period_label(d), p.muted));
    lines.push(Line::default());
    lines.extend(breakdown(a, d, p, w));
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
        for r in &d.ranking {
            lines.push(rank(r, d.selection.by, w, p, &a.cfg.ui.units))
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
        lines.push(text("左右 期間   b 分類切替   m モデル絞込", p.muted));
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
        lines.push(spark(series, w, p, Some(k)))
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
        lines.push(text("上下 区間   左右 範囲   g 粒度   c 日付指定", p.muted));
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
        lines.push(Line::from(vec![
            Span::styled(time, if j + start == k { p.accent } else { p.muted }),
            bar(b.total, peak, size, p),
            Span::styled(format!("{value:>count$}"), p.base),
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
        text("r 再収集   R 全件検査   4 収集元を編集", p.secondary),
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
        lines.push(pair(&cell(key, 9), action, p))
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
        let s = if w >= 48 || active {
            format!("{k} {label}")
        } else {
            k.to_owned()
        };
        let title = if active {
            format!("[{s}]")
        } else {
            format!(" {s} ")
        };
        parts.push(Span::styled(
            title,
            if active { p.selected } else { p.muted },
        ));
    }
    Line::from(parts)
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
    if a.dates.is_some() {
        return text(
            if w < 39 {
                " Enter 決定 "
            } else {
                " Enter 決定   Esc 取消 "
            },
            p.secondary,
        );
    }
    if a.page == Page::Settings {
        return text(
            if a.settings.as_ref().is_some_and(|s| s.editing()) {
                " Enter 決定   Esc 取消 "
            } else if w >= 39 {
                " s 保存   Esc 戻る   q 終了 "
            } else {
                " s 保存 "
            },
            p.secondary,
        );
    }
    if a.page == Page::Compact {
        return text(
            if w >= 41 {
                " Enter 詳細   4 設定   ? 操作   q 終了 "
            } else if w >= 23 {
                " Enter 詳細   q 終了 "
            } else {
                " Enter "
            },
            p.muted,
        );
    }
    let status = if a.pinned {
        "固定中"
    } else {
        "自動縮小"
    };
    let action = if w >= 54 {
        "   Space 固定切替   Esc 縮小   q 終了"
    } else if w >= 24 {
        "  Esc 縮小"
    } else {
        ""
    };
    text(
        format!(" {status}{action} "),
        if a.pinned { p.accent } else { p.muted },
    )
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
    let mut block = Block::bordered()
        .border_set(borders)
        .border_style(p.border)
        .style(p.base)
        .title_top(text(" TokTock ", p.accent))
        .title_bottom(hint(a, p, w).right_aligned());
    if w >= 21 {
        block = block.title_top(compact_status(a, p, w).right_aligned());
    }
    let mut area = block.inner(rect);
    frame.render_widget(block, rect);
    if w >= 34 {
        area.x += 1;
        area.width -= 2;
    }
    let width = area.width as usize;
    if !compact && area.height >= 3 {
        put_line(frame, &mut area, tabs(a.page, p, width));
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
    } else if !compact && area.height >= 6 && a.page != Page::Help {
        let tz = a.cfg.general.timezone.to_string();
        let note = if a.pending_query {
            "集計中"
        } else if a.scanning {
            "収集中"
        } else {
            ""
        };
        let label = clip(
            &a.filter_name(),
            width.saturating_sub(tz.width() + note.width() + 5),
        );
        put_line(
            frame,
            &mut area,
            text(format!("{label}   {tz}  {note}"), p.muted),
        );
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
        (Some(d), Page::Summary) => overview(a, d, p, width),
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
            let draw = |selected| {
                let area = Rect::new(0, 0, 3, 1);
                let mut row = Buffer::empty(area);
                spark(&buckets, 3, p, selected).render(area, &mut row);
                row
            };
            let plain = draw(None);
            for i in 0..buckets.len() {
                let marked = draw(Some(i));
                let pos = (i as u16, 0);
                let bar = &marked[pos];
                assert_eq!(bar.symbol(), plain[pos].symbol());
                assert_eq!(bar.bg, plain[pos].bg);
                assert!(!bar.modifier.contains(Modifier::REVERSED));
                assert_ne!(bar.style(), plain[pos].style());
            }
        }
    }
}
