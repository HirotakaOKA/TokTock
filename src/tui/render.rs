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

#[cfg(windows)]
use ratatui::style::Color;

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
pub(in crate::tui) mod demand_chart;
mod intro;
pub(super) use intro::Phase;
mod limits;
mod motion;
mod navigation;
mod wordmark;
pub(super) use motion::Motion;

#[cfg(windows)]
use std::cell::RefCell;

#[cfg(windows)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::tui) struct NativeCellRect {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

#[cfg(windows)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::tui) struct NativeActivityMetrics {
    pub side_px: i32,
    pub gap_px: i32,
    pub pitch_px: i32,
}

#[cfg(windows)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::tui) enum NativeActivityState {
    Missing,
    Zero,
    Positive(usize),
}

#[cfg(windows)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::tui) struct NativeActivityCell {
    pub base_x: i32,
    pub x_offset_px: i32,
    pub fallback_x: i32,
    pub base_y: i32,
    pub y_offset_px: i32,
    pub fallback_y: i32,
    pub state: NativeActivityState,
}

#[cfg(windows)]
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::tui) struct NativeActivityLabel {
    pub base_y: i32,
    pub y_offset_px: i32,
    pub fallback_y: i32,
    pub text: &'static str,
}

#[cfg(windows)]
#[derive(Clone, Debug, PartialEq)]
pub(in crate::tui) enum NativeOverlay {
    Demand {
        bounds: NativeCellRect,
        clip: NativeCellRect,
        model: demand_chart::PlotModel,
        colors: [Color; 3],
    },
    Activity {
        clip: NativeCellRect,
        metrics: NativeActivityMetrics,
        cells: Vec<NativeActivityCell>,
        labels: Vec<NativeActivityLabel>,
        colors: [Color; 6],
    },
}

#[cfg(windows)]
#[derive(Clone, Debug, PartialEq)]
pub(in crate::tui) struct NativeFrame {
    pub generation: u64,
    pub cell: (i32, i32),
    pub dpi: u32,
    pub overlays: Vec<NativeOverlay>,
}

#[cfg(windows)]
impl NativeFrame {
    pub fn matches(&self, generation: u64, cell: (i32, i32), dpi: u32) -> bool {
        self.generation == generation && self.cell == cell && self.dpi == dpi
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct ActivityLayout {
    weeks: usize,
    cell_width: i32,
    rows: usize,
    metrics: NativeActivityMetricsCompat,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct NativeActivityMetricsCompat {
    side_px: i32,
    gap_px: i32,
    pitch_px: i32,
}

impl ActivityLayout {
    fn column(self, week: usize) -> usize {
        ((week as i32 * self.metrics.pitch_px + self.cell_width / 2) / self.cell_width) as usize
    }
}

#[cfg(windows)]
#[derive(Clone, Debug)]
enum PendingOverlay {
    Demand {
        row: usize,
        width: usize,
        model: demand_chart::PlotModel,
        colors: [Color; 3],
    },
    Activity {
        layout: ActivityLayout,
        cells: Vec<(usize, usize, usize, usize, NativeActivityState)>,
        labels: Vec<(usize, usize, &'static str)>,
        colors: [Color; 6],
    },
}

#[cfg(windows)]
struct NativeCollector {
    generation: u64,
    cell: (i32, i32),
    dpi: u32,
    layout: Option<(Rect, usize)>,
    pending: Vec<PendingOverlay>,
}

#[cfg(windows)]
thread_local! {
    static NATIVE_COLLECTOR: RefCell<Option<NativeCollector>> = const { RefCell::new(None) };
}

#[cfg(all(windows, test))]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct NativeTestCounts {
    demand_scans: usize,
    demand_models: usize,
    activity_scans: usize,
    activity_models: usize,
}

#[cfg(all(windows, test))]
thread_local! {
    static NATIVE_TEST_COUNTS: RefCell<NativeTestCounts> = RefCell::new(NativeTestCounts::default());
}

#[cfg(all(windows, test))]
fn native_record_test_count(update: impl FnOnce(&mut NativeTestCounts)) {
    if NATIVE_COLLECTOR.with(|slot| slot.borrow().is_some()) {
        NATIVE_TEST_COUNTS.with(|counts| update(&mut counts.borrow_mut()));
    }
}

#[cfg(all(windows, test))]
pub(super) fn native_record_demand_scan() {
    native_record_test_count(|counts| counts.demand_scans += 1);
}

#[cfg(all(windows, test))]
fn native_take_test_counts() -> NativeTestCounts {
    NATIVE_TEST_COUNTS.with(|counts| std::mem::take(&mut *counts.borrow_mut()))
}

#[cfg(windows)]
pub(in crate::tui) struct NativeScope {
    generation: u64,
    active: bool,
}

#[cfg(windows)]
pub(in crate::tui) fn native_scope(generation: u64, cell: (i32, i32), dpi: u32) -> NativeScope {
    NATIVE_COLLECTOR.with(|slot| {
        slot.replace(Some(NativeCollector {
            generation,
            cell,
            dpi,
            layout: None,
            pending: Vec::new(),
        }));
    });
    NativeScope {
        generation,
        active: true,
    }
}

#[cfg(windows)]
impl NativeScope {
    pub fn finish(mut self) -> Option<NativeFrame> {
        self.active = false;
        let collector = NATIVE_COLLECTOR.with(|slot| slot.borrow_mut().take())?;
        if collector.generation != self.generation {
            return None;
        }
        let (area, scroll) = collector.layout?;
        let clip = NativeCellRect {
            x: i32::from(area.x),
            y: i32::from(area.y),
            width: i32::from(area.width),
            height: i32::from(area.height),
        };
        let mut overlays = Vec::new();
        for pending in collector.pending {
            match pending {
                PendingOverlay::Demand {
                    row,
                    width,
                    model,
                    colors,
                } => overlays.push(NativeOverlay::Demand {
                    bounds: NativeCellRect {
                        x: i32::from(area.x) + 5,
                        y: i32::from(area.y) + row as i32 - scroll as i32,
                        width: width.saturating_sub(5) as i32,
                        height: 5,
                    },
                    clip,
                    model,
                    colors,
                }),
                PendingOverlay::Activity {
                    layout,
                    cells,
                    labels,
                    colors,
                } => {
                    let cells = cells
                        .into_iter()
                        .map(
                            |(row, fallback_column, week, weekday, state)| NativeActivityCell {
                                base_x: i32::from(area.x) + 4,
                                x_offset_px: week as i32 * layout.metrics.pitch_px,
                                fallback_x: i32::from(area.x) + 4 + fallback_column as i32,
                                base_y: i32::from(area.y) + row.saturating_sub(weekday) as i32
                                    - scroll as i32,
                                y_offset_px: weekday as i32 * layout.metrics.pitch_px,
                                fallback_y: i32::from(area.y) + row as i32 - scroll as i32,
                                state,
                            },
                        )
                        .collect::<Vec<_>>();
                    let labels = labels
                        .into_iter()
                        .map(|(row, weekday, text)| NativeActivityLabel {
                            base_y: i32::from(area.y) + row.saturating_sub(weekday) as i32
                                - scroll as i32,
                            y_offset_px: weekday as i32 * layout.metrics.pitch_px,
                            fallback_y: i32::from(area.y) + row as i32 - scroll as i32,
                            text,
                        })
                        .collect();
                    if !cells.is_empty() {
                        overlays.push(NativeOverlay::Activity {
                            clip,
                            metrics: NativeActivityMetrics {
                                side_px: layout.metrics.side_px,
                                gap_px: layout.metrics.gap_px,
                                pitch_px: layout.metrics.pitch_px,
                            },
                            cells,
                            labels,
                            colors,
                        });
                    }
                }
            }
        }
        (!overlays.is_empty()).then_some(NativeFrame {
            generation: collector.generation,
            cell: collector.cell,
            dpi: collector.dpi,
            overlays,
        })
    }
}

#[cfg(windows)]
impl Drop for NativeScope {
    fn drop(&mut self) {
        if self.active {
            NATIVE_COLLECTOR.with(|slot| {
                let mut slot = slot.borrow_mut();
                if slot
                    .as_ref()
                    .is_some_and(|collector| collector.generation == self.generation)
                {
                    slot.take();
                }
            });
        }
    }
}

#[cfg(windows)]
fn native_finish_layout(area: Rect, scroll: usize) {
    NATIVE_COLLECTOR.with(|slot| {
        if let Some(collector) = slot.borrow_mut().as_mut() {
            collector.layout = Some((area, scroll));
        }
    });
}

#[cfg(windows)]
pub(super) fn native_demand(row: usize, width: usize, model: demand_chart::PlotModel, p: Palette) {
    #[cfg(test)]
    native_record_test_count(|counts| counts.demand_models += 1);
    NATIVE_COLLECTOR.with(|slot| {
        if let Some(collector) = slot.borrow_mut().as_mut() {
            collector.pending.push(PendingOverlay::Demand {
                row,
                width,
                model,
                colors: [
                    p.accent.fg.unwrap_or(Color::Reset),
                    p.muted.fg.unwrap_or(Color::Reset),
                    p.border.fg.unwrap_or(Color::Reset),
                ],
            });
        }
    });
}

#[cfg(windows)]
fn native_activity_begin(layout: ActivityLayout, p: Palette) {
    #[cfg(test)]
    native_record_test_count(|counts| counts.activity_models += 1);
    NATIVE_COLLECTOR.with(|slot| {
        if let Some(collector) = slot.borrow_mut().as_mut() {
            collector.pending.push(PendingOverlay::Activity {
                layout,
                cells: Vec::new(),
                labels: Vec::new(),
                colors: [
                    p.muted.fg.unwrap_or(Color::Reset),
                    p.muted.fg.unwrap_or(Color::Reset),
                    p.accent.fg.unwrap_or(Color::Reset),
                    p.accent.fg.unwrap_or(Color::Reset),
                    p.accent.fg.unwrap_or(Color::Reset),
                    p.accent.fg.unwrap_or(Color::Reset),
                ],
            });
        }
    });
}

#[cfg(windows)]
fn native_activity_label(row: usize, weekday: usize, text: &'static str) {
    NATIVE_COLLECTOR.with(|slot| {
        let mut slot = slot.borrow_mut();
        let Some(PendingOverlay::Activity { labels, .. }) = slot
            .as_mut()
            .and_then(|collector| collector.pending.last_mut())
        else {
            return;
        };
        labels.push((row, weekday, text));
    });
}

#[cfg(windows)]
fn native_activity_cell(
    row: usize,
    fallback_column: usize,
    week: usize,
    weekday: usize,
    state: NativeActivityState,
) {
    NATIVE_COLLECTOR.with(|slot| {
        let mut slot = slot.borrow_mut();
        let Some(PendingOverlay::Activity { cells, .. }) = slot
            .as_mut()
            .and_then(|collector| collector.pending.last_mut())
        else {
            return;
        };
        cells.push((row, fallback_column, week, weekday, state));
    });
}

fn activity_layout(width: usize) -> ActivityLayout {
    let fallback = || ActivityLayout {
        weeks: width.saturating_sub(4).clamp(1, 53),
        cell_width: 1,
        rows: 7,
        metrics: NativeActivityMetricsCompat {
            side_px: 1,
            gap_px: 0,
            pitch_px: 1,
        },
    };
    #[cfg(not(windows))]
    return fallback();
    #[cfg(windows)]
    {
        NATIVE_COLLECTOR.with(|slot| {
            let slot = slot.borrow();
            let Some(collector) = slot.as_ref() else {
                return fallback();
            };
            let (cell_width, cell_height) = collector.cell;
            let scale = collector.dpi.max(1) as f64 / 96.0;
            let side_dip = (cell_height as f64 / scale - 2.5).clamp(10.0, 14.0);
            let gap_dip = 2.5_f64;
            let side_px = (side_dip * scale).floor().max(1.0) as i32;
            let gap_px = (gap_dip * scale).round().max(1.0) as i32;
            let pitch_px = side_px + gap_px;
            let available = width.saturating_sub(4) as i32 * cell_width;
            ActivityLayout {
                weeks: ((available + gap_px) / pitch_px).clamp(1, 53) as usize,
                cell_width,
                rows: ((6 * pitch_px + side_px + cell_height - 1) / cell_height).max(7) as usize,
                metrics: NativeActivityMetricsCompat {
                    side_px,
                    gap_px,
                    pitch_px,
                },
            }
        })
    }
}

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
    d.model_ranking
        .iter()
        .take(3)
        .filter(|row| !row.is_other)
        .map(|row| (short_name(Group::Model, &row.name).to_owned(), row.share))
        .collect()
}
fn mix(d: &Dashboard, p: Palette, width: usize, height: usize) -> Vec<Text> {
    if height == 0 {
        return Vec::new();
    }
    let rows = mix_rows(d);
    let range_label = d.selection.range.label();
    let label = format!("{range_label} / model ");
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
        let prefix = if width >= 19 { range_label.width() } else { 0 };
        let room = width.saturating_sub(prefix + 7);
        let name = if room >= 15 { room.min(18) - 5 } else { room };
        return rows
            .iter()
            .enumerate()
            .map(|(i, (key, share))| {
                let tone = p.model(i);
                let mut spans = vec![
                    Span::styled(
                        cell(if i == 0 { &range_label } else { "" }, prefix),
                        p.muted,
                    ),
                    Span::styled(format!("{} ", p.model_marker()), tone),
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
    let compact_prefix = format!("{range_label} ");
    let prefix = if width >= 66 {
        label.as_str()
    } else if width >= 39 {
        compact_prefix.as_str()
    } else {
        ""
    };
    let mut parts = vec![Span::styled(prefix.to_owned(), p.muted)];
    let labels: Vec<_> = rows.iter().map(|(_, s)| ratio(*s)).collect();
    let n = rows.len();
    let names: usize = rows.iter().map(|(s, _)| s.width()).sum();
    let fixed = prefix.width() + labels.iter().map(String::len).sum::<usize>() + 3 * n - 2;
    let markers = width >= fixed + 9 * n;
    let fixed = fixed + if markers { 2 * n } else { 0 };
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
            parts.push(Span::styled(symbols[i].repeat(end - start), p.model(i)));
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
            if markers {
                parts.push(Span::styled(format!("{} ", p.model_marker()), p.model(i)));
            }
            parts.push(Span::styled(model_label(&name, widths[i]), p.model(i)));
            parts.push(Span::raw(" "));
        }
        parts.push(Span::styled(pct, p.model(i).add_modifier(Modifier::BOLD)));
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
    index: usize,
    a: &App,
    p: Palette,
    width: usize,
    legend: bool,
    value_width: usize,
) -> Text {
    let group = if a.page == Page::Models {
        a.selection.by
    } else {
        Group::Model
    };
    let tone = p.model(if row.is_other { 16 } else { index });
    let name = if row.is_other {
        "Other (rest)"
    } else {
        short_name(group, &row.name)
    };
    let value = amount(row.total, &a.cfg.ui.units, a.cfg.ui.decimal_places);
    let value_width = value_width.max(value.width());
    let show_value = width >= value_width + if legend { 15 } else { 22 };
    let val = if show_value {
        format!(" {value:>value_width$}")
    } else {
        String::new()
    };
    let room = width.saturating_sub(7 + val.width());
    let label = if legend || room < 10 {
        room
    } else {
        (room * 2 / 3).min(32)
    };
    let mut spans = vec![
        Span::styled(format!("{} ", p.model_marker()), tone),
        Span::styled(
            cell(&model_label(name, label), label),
            if a.page == Page::Models && index == a.model_cursor {
                p.selected
            } else {
                p.base
            },
        ),
    ];
    if room > label {
        spans.push(Span::raw(" "));
        spans.extend(chart::meter(row.share, room - label - 1, p, tone));
    }
    spans.push(Span::styled(val, p.base));
    spans.push(Span::styled(
        format!("{:>5}", ratio(row.share)),
        tone.add_modifier(Modifier::BOLD),
    ));
    Line::from(spans)
}

fn model_list(a: &App, d: &Dashboard, p: Palette, w: usize) -> Vec<Text> {
    let rows = &d.model_ranking;
    let n = rows.iter().take_while(|r| !r.is_other).count().min(16);
    let label = format!("{} by model", a.scope());
    let mut lines = vec![heading(&label, p, w)];
    if let Some(other) = rows.iter().find(|r| r.is_other) {
        let summary = format!(
            "{} Other (rest) {} {}",
            p.model_marker(),
            amount(other.total, &a.cfg.ui.units, a.cfg.ui.decimal_places),
            ratio(other.share)
        );
        if w >= label.width() + summary.width() + 3 {
            lines[0] = heading(&label, p, w - summary.width() - 1);
            lines[0].push_span(Span::styled(format!(" {summary}"), p.model(16)));
        } else {
            lines.push(text(summary, p.model(16)));
        }
    }
    if n == 0 {
        lines.push(text("No matching usage.", p.muted));
    }
    let two = w >= 60;
    let col = if two { (w - 2) / 2 } else { w };
    let widest = |column: &[Row]| {
        column
            .iter()
            .map(|r| amount(r.total, &a.cfg.ui.units, a.cfg.ui.decimal_places).width())
            .max()
            .unwrap_or_default()
    };
    let split = if two { n.min(8) } else { n };
    let left = widest(&rows[..split]);
    let right = widest(&rows[split..n]);
    for i in 0..split {
        let mut line = rank(&rows[i], i, a, p, col, a.legend_below, left);
        if two && i + 8 < n {
            line.push_span(Span::raw(
                " ".repeat((col + 2).saturating_sub(line.width())),
            ));
            line.spans
                .extend(rank(&rows[i + 8], i + 8, a, p, col, a.legend_below, right).spans);
        }
        lines.push(line);
    }
    lines
}

fn share_strip(d: &Dashboard, p: Palette, w: usize) -> Text {
    let mut line = Line::default();
    let mut sum = 0.;
    let mut start = 0;
    for (i, row) in d.model_ranking.iter().enumerate() {
        sum += row.share;
        let end = (sum * w as f64).round() as usize;
        let tone = p.model(if row.is_other { 16 } else { i });
        line.push_span(Span::styled(
            if p.ascii { "#" } else { "█" }.repeat(end - start),
            tone,
        ));
        start = end;
    }
    line
}

// Keep each label with its value, wrapping only between fields.
fn pack(fields: impl IntoIterator<Item = Text>, w: usize) -> Vec<Text> {
    let mut lines = Vec::new();
    let mut line = Line::default();
    for field in fields {
        if !line.spans.is_empty() {
            if line.width() + field.width() + 3 > w {
                lines.push(std::mem::take(&mut line));
            } else {
                line.push_span(Span::raw("   "));
            }
        }
        let style = field.style;
        line.spans
            .extend(field.spans.into_iter().map(|s| s.patch_style(style)));
    }
    if !line.spans.is_empty() {
        lines.push(line);
    }
    lines
}

fn stats(a: &App, t: Totals, p: Palette, w: usize) -> Vec<Text> {
    let mut fields = Vec::new();
    for (label, n) in [
        ("Uncached", t.input_uncached),
        ("Cache read", t.cache_read),
        ("Cache write", t.cache_write),
        ("Output", t.output),
        ("incl. reasoning", t.reasoning),
    ] {
        fields.push(pair(
            label,
            amount(n, &a.cfg.ui.units, a.cfg.ui.decimal_places),
            p,
        ));
    }
    fields.push(pair("Events", t.events.to_string(), p));
    fields.push(pair("Unknown model", t.unknown_model_events.to_string(), p));
    if t.turn_model_events > 0 {
        fields.push(pair(
            "From turn metadata",
            t.turn_model_events.to_string(),
            p,
        ));
    }
    let mut lines = pack(fields, w);
    lines.extend(pack(
        [
            pair("Quality", format!("Confirmed {}", t.confirmed), p),
            pair("Derived", t.derived.to_string(), p),
            pair("Partial", t.partial.to_string(), p),
            pair("Unknown", t.unknown.to_string(), p),
        ],
        w,
    ));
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
        format!(
            "Range {}  |  Left/Right  Up/Down  V Layout",
            d.selection.range.label()
        ),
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
    let mut models = model_list(a, d, p, w);
    let mut footer = stats(a, d.trend, p, w);
    if a.cfg.quota.account_usage {
        limits::account_details(a, p, w, now, &mut footer);
    }
    let room = h.saturating_sub(
        lines.len() - logo_rows + models.len() + footer.len() + usize::from(a.legend_below),
    );
    if a.legend_below {
        lines.push(share_strip(d, p, w));
    } else {
        lines.append(&mut models);
    }
    let (month, ticks) = if let Some((month, ticks)) = chart::overview_scale(d, w, p) {
        (month, Some(ticks))
    } else if room >= 3 {
        (None, chart::scale(d, w, p))
    } else {
        (None, None)
    };
    let rows = room
        .saturating_sub(usize::from(month.is_some()) + usize::from(ticks.is_some()))
        .clamp(1, 8);
    lines.extend(month);
    lines.extend(chart::history(&d.series, &d.model_series, w, rows, p, None));
    lines.extend(ticks);
    if a.legend_below {
        lines.extend(models);
    }
    lines.extend(footer);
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
        let (lines, logo) = overview(a, d, p, w, 96, Timestamp::now().as_second(), &mut clock);
        lines.len() - logo
    });
    // Border, tabs and the optional context line.
    lines + 4
}

fn detail_lines(value: &str, w: usize, p: Palette) -> Vec<Text> {
    let mut lines = Vec::new();
    let mut buf = String::new();
    let mut used = 0;
    for ch in value.chars() {
        let size = ch.width().unwrap_or(0);
        if used + size > w && used > 0 {
            lines.push(text(std::mem::take(&mut buf), p.base));
            used = 0;
        }
        buf.push(ch);
        used += size;
    }
    lines.push(text(buf, p.base));
    lines
}

fn breakdown(a: &App, d: &Dashboard, p: Palette, w: usize, h: usize) -> Vec<Text> {
    let t = d.trend;
    let (group, ranking) = (d.selection.by, &d.ranking);
    let mut lines = navigation::ranges(a, p, w);
    if a.inspecting
        && let Some(r) = ranking.get(a.model_cursor)
    {
        let mut info = vec![text(
            format!(
                "Item  {} tokens  {}  i Back",
                amount(r.total, &a.cfg.ui.units, a.cfg.ui.decimal_places),
                ratio(r.share)
            ),
            p.key,
        )];
        info.extend(detail_lines(
            if r.is_other { "Other (rest)" } else { &r.name },
            w,
            p,
        ));
        return info;
    }
    lines.push(heading(
        &format!(
            "{} by {}   {} tokens",
            a.scope(),
            group_name(group),
            amount(t.total, &a.cfg.ui.units, a.cfg.ui.decimal_places)
        ),
        p,
        w,
    ));
    // Keep the selected row visible even when the headings alone fill the pane.
    if lines.len() >= h {
        lines.drain(..lines.len() - h.saturating_sub(1));
    }
    if ranking.is_empty() {
        lines.push(text("No matching usage.", p.muted));
    } else {
        for (i, r) in ranking.iter().enumerate() {
            lines.push(rank(r, i, a, p, w, false, 0));
        }
    }
    lines.extend(stats(a, t, p, w));
    if a.page == Page::Models {
        lines.push(key_hints(
            &[
                ("Left/Right", "Period"),
                ("b", "Group by"),
                ("i", "Item"),
                ("m", "Model filter"),
            ],
            p,
        ));
        if let Some(r) = ranking.get(a.model_cursor.min(ranking.len().saturating_sub(1))) {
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
    let calendar = match d.selection.range {
        crate::dashboard::Range::Preset(i) => crate::config::Ui::RANGES[i],
        _ => "",
    };
    let preset = if overview { calendar } else { "" };
    let format = match preset {
        "today" => "%Y/%m/%d %a",
        "24h" => "%m/%d %a %H:%M",
        "month" | "12m" => "%Y/%m",
        "year" => "%Y",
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
    let start = tz.local(d.window.start);
    let nonstandard_calendar_origin = match calendar {
        "today" => start.strftime("%H:%M").to_string() != "00:00",
        "week" => start.strftime("%u %H:%M").to_string() != "1 00:00",
        "month" => start.strftime("%d %H:%M").to_string() != "01 00:00",
        "year" => start.strftime("%m/%d %H:%M").to_string() != "01/01 00:00",
        _ => false,
    };
    if nonstandard_calendar_origin {
        let detailed_format = "%Y/%m/%d %H:%M";
        return format!(
            "{} - {}  {unit}",
            start.strftime(detailed_format),
            tz.local(d.window.end).strftime(detailed_format)
        );
    }
    let start = start.strftime(format).to_string();
    if matches!(preset, "today" | "month" | "year") {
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

const ACTIVITY_POSITIVE: [&str; 4] = ["▂", "▄", "▆", "█"];

fn activity_p95(mut totals: Vec<i64>) -> Option<f64> {
    totals.retain(|total| *total > 0);
    totals.sort_unstable();
    let last = totals.len().checked_sub(1)?;
    let scaled = 95 * last;
    let lower = scaled / 100;
    let upper = scaled.div_ceil(100);
    let remainder = scaled % 100;
    Some(totals[lower] as f64 + (totals[upper] - totals[lower]) as f64 * remainder as f64 / 100.0)
}

fn activity_level(total: i64, p95: f64) -> usize {
    let total = total as f64;
    if total >= p95 * 0.75 {
        3
    } else if total >= p95 * 0.50 {
        2
    } else if total >= p95 * 0.25 {
        1
    } else {
        0
    }
}

fn activity_chunks(padding: usize, day_count: usize, width: usize) -> Vec<(usize, usize)> {
    if day_count == 0 {
        return Vec::new();
    }
    let weeks = (padding + day_count).div_ceil(7);
    let columns = width.saturating_sub(4).clamp(1, 53);
    (0..weeks)
        .step_by(columns)
        .map(|start| (start, (start + columns).min(weeks)))
        .collect()
}

fn activity_label_columns(
    keys: &[String],
    labels: &[String],
    padding: usize,
    start: usize,
    end: usize,
) -> Vec<(usize, String)> {
    debug_assert_eq!(keys.len(), labels.len());
    if keys.is_empty() || start >= end {
        return Vec::new();
    }
    let first = (start * 7).saturating_sub(padding).min(keys.len() - 1);
    let last = (end * 7).saturating_sub(padding).min(keys.len());
    if first >= last {
        return Vec::new();
    }
    let mut result = vec![((padding + first) / 7 - start, labels[first].clone())];
    for index in first + 1..last {
        if keys[index] != keys[index - 1] {
            result.push(((padding + index) / 7 - start, labels[index].clone()));
        }
    }
    result
}

fn place_activity_label(line: &mut [char], column: usize, label: &str) {
    let Some(end) = column.checked_add(label.chars().count()) else {
        return;
    };
    let Some(cells) = line.get_mut(column..end) else {
        return;
    };
    if cells.iter().any(|cell| *cell != ' ') {
        return;
    }
    for (cell, value) in cells.iter_mut().zip(label.chars()) {
        *cell = value;
    }
}

fn activity_text_lines(value: &str, style: Style, width: usize) -> Vec<Text> {
    let mut result = Vec::new();
    let mut line = String::new();
    for word in value.split_whitespace() {
        if line.is_empty() {
            line.push_str(word);
        } else if line.width() + 1 + word.width() <= width {
            line.push(' ');
            line.push_str(word);
        } else {
            result.push(text(line, style));
            line = word.to_owned();
        }
    }
    if !line.is_empty() || result.is_empty() {
        result.push(text(line, style));
    }
    result
}

fn activity(a: &App, d: &Dashboard, p: Palette, width: usize) -> Vec<Text> {
    let tz = &d.summary.timezone;
    let days = &d.activity_days;
    #[cfg(all(windows, test))]
    native_record_test_count(|counts| counts.activity_scans += 1);
    let mut recorded = 0;
    let mut positive = 0;
    let mut positive_totals = Vec::new();
    let mut peak = None;
    for (index, day) in days.iter().enumerate() {
        if day.events == 0 {
            continue;
        }
        recorded += 1;
        if day.total > 0 {
            positive += 1;
            positive_totals.push(day.total);
        }
        if peak.is_none_or(|best: usize| day.total >= days[best].total) {
            peak = Some(index);
        }
    }
    let peak_total = peak.map_or(0, |index| days[index].total);
    let p95 = activity_p95(positive_totals);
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
    ];
    lines.extend(activity_text_lines(
        &format!(
            "{recorded} days with records  |  {positive} positive days  |  Peak {} tokens",
            amount(peak_total, &a.cfg.ui.units, a.cfg.ui.decimal_places)
        ),
        p.secondary,
        width,
    ));
    lines.extend(activity_text_lines(
        "□ No records  ░ Zero  ▂▄▆█ Positive",
        p.muted,
        width,
    ));
    if let Some(value) = p95 {
        let formatted = |value: f64| {
            amount(
                value.round() as i128,
                &a.cfg.ui.units,
                a.cfg.ui.decimal_places,
            )
        };
        lines.extend(activity_text_lines(
            &format!(
                "P95 {}  |  Thresholds {} / {} / {}",
                formatted(value),
                formatted(value * 0.25),
                formatted(value * 0.50),
                formatted(value * 0.75)
            ),
            p.secondary,
            width,
        ));
    } else {
        lines.extend(activity_text_lines(
            "P95 n/a (no positive records)",
            p.secondary,
            width,
        ));
    }
    if let Some(peak) = peak.map(|index| &days[index]) {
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
    let month_keys = days
        .iter()
        .map(|day| tz.local(day.start).strftime("%Y-%m").to_string())
        .collect::<Vec<_>>();
    let month_labels = days
        .iter()
        .map(|day| tz.local(day.start).strftime("%b").to_string())
        .collect::<Vec<_>>();
    let year_labels = days
        .iter()
        .map(|day| tz.local(day.start).strftime("%Y").to_string())
        .collect::<Vec<_>>();
    let layout = activity_layout(width);
    #[cfg(windows)]
    native_activity_begin(layout, p);
    for (start, end) in activity_chunks(padding, days.len(), layout.weeks + 4) {
        let date = |index: usize| tz.local(days[index.min(days.len() - 1)].start).date();
        lines.push(text(
            format!(
                "{} to {}",
                date((start * 7).saturating_sub(padding)),
                date((end * 7).saturating_sub(padding + 1))
            ),
            p.muted,
        ));
        let labels = |keys: &[String], values: &[String], newest_first: bool| {
            let mut line = vec![' '; layout.column(end - start - 1) + 1];
            let mut labels = activity_label_columns(keys, values, padding, start, end);
            if newest_first {
                labels.reverse();
            }
            for (week, label) in labels {
                place_activity_label(&mut line, layout.column(week), &label);
            }
            line.into_iter().collect::<String>()
        };
        lines.push(text(
            format!("    {}", labels(&year_labels, &year_labels, false)),
            p.muted,
        ));
        lines.push(text(
            format!(
                "    {}",
                labels(&month_keys, &month_labels, layout.metrics.pitch_px > 1)
            ),
            p.muted,
        ));
        for (offset, weekday) in ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"]
            .into_iter()
            .enumerate()
        {
            #[cfg(windows)]
            let row = lines.len();
            #[cfg(windows)]
            native_activity_label(row, offset, weekday);
            let mut line = text(format!("{weekday} "), p.muted);
            let mut column = 0;
            for week in start..end {
                let local_week = week - start;
                let target = layout.column(local_week);
                if target > column {
                    line.push_span(Span::raw(" ".repeat(target - column)));
                }
                let day = (week * 7 + offset)
                    .checked_sub(padding)
                    .and_then(|i| days.get(i));
                let (cell, style) = match day {
                    None => (" ", p.muted),
                    Some(day) if day.events == 0 => ("□", p.muted),
                    Some(day) if day.total == 0 => ("░", p.muted),
                    Some(day) => {
                        let level = activity_level(day.total, p95.unwrap_or(day.total as f64));
                        (ACTIVITY_POSITIVE[level], p.series[level])
                    }
                };
                line.push_span(Span::styled(cell, style));
                #[cfg(windows)]
                if let Some(day) = day {
                    let state = if day.events == 0 {
                        NativeActivityState::Missing
                    } else if day.total == 0 {
                        NativeActivityState::Zero
                    } else {
                        NativeActivityState::Positive(activity_level(
                            day.total,
                            p95.unwrap_or(day.total as f64),
                        ))
                    };
                    native_activity_cell(row, target, local_week, offset, state);
                }
                column = target + 1;
            }
            lines.push(line);
        }
        for _ in 7..layout.rows {
            lines.push(text("", p.muted));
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
        let rows = h.saturating_sub(11).clamp(1, 8);
        lines.extend(chart::history(series, &d.model_series, w, rows, p, Some(k)));
        if rows > 1 {
            lines.extend(chart::trend_scale(d, w, p, k));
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
    if a.inspecting {
        let mut detail = vec![selected_line];
        if let Some(values) = d.model_series.get(k) {
            for (index, (r, value)) in d.model_ranking.iter().zip(values).enumerate() {
                let name = if r.is_other { "Other (rest)" } else { &r.name };
                let mut rows = detail_lines(
                    &format!(
                        "{} {}  {}",
                        p.model_marker(),
                        amount(*value, &a.cfg.ui.units, a.cfg.ui.decimal_places),
                        name
                    ),
                    w,
                    p,
                );
                for line in &mut rows {
                    line.spans[0].style = p.model(index);
                }
                detail.extend(rows);
            }
        }
        return detail;
    }
    if h <= lines.len() {
        lines.truncate(h.saturating_sub(1));
        lines.push(selected_line);
        return lines;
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
            "Every {}s   Keep {} days",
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
        ("Tab", "Next tab / Shift+Tab previous"),
        ("p", "Switch provider"),
        ("m", "Filter by model"),
        ("b", "Group by model, provider, agent or project"),
        ("0", "Clear filters"),
        ("Left/Right", "Change range in Overview, Trend or Breakdown"),
        (
            "Up/Down",
            "Switch Overview range; select Trend time or Breakdown row",
        ),
        ("g", "Change the trend interval"),
        ("c", "Enter start and end dates"),
        ("r / R", "Scan changes / verify all files"),
        ("V", "Overview: switch model bars / legend"),
        ("i", "Trend / Breakdown: toggle details, arrows scroll"),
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
                " ! Check logs "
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

fn context(filter: &str, timezone: &str, p: Palette, width: usize) -> Text {
    let zone = clip(timezone, width);
    let label = model_label(filter, width.saturating_sub(zone.width() + 3));
    text(
        format!("{}{}", cell(&label, width - zone.width()), zone),
        p.muted,
    )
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
    let rect = if (a.desktop_colors && !compact) || a.page == Page::Summary {
        Rect {
            width: frame.area().width.min(160),
            height: frame.area().height.min(96),
            ..frame.area()
        }
    } else {
        frame_size(frame.area(), compact)
    };
    a.area = rect;
    a.tab_hits.clear();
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
        let mut menu = navigation::tabs(a, p, area);
        if area.height >= 7 && a.settings.is_none() && a.dates.is_none() && a.page != Page::Help {
            let timezone = if a.desktop_colors {
                String::new()
            } else {
                a.cfg.general.timezone.to_string()
            };
            let filter = a.filter_name();
            let remaining = width.saturating_sub(menu.width() + 3);
            let status_width = timezone.width();
            if remaining >= filter.width() + 3 + status_width {
                menu.push_span(Span::raw("   "));
                menu.spans
                    .extend(context(&filter, &timezone, p, remaining).spans);
                put_line(frame, &mut area, menu);
            } else {
                put_line(frame, &mut area, menu);
                put_line(frame, &mut area, context(&filter, &timezone, p, width));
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
    if a.page == Page::Models
        && let Some(d) = &a.data
        && d.selection == a.selection
    {
        a.model_cursor = a.model_cursor.min(d.ranking.len().saturating_sub(1));
    }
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
        (Some(d), Page::Summary) => overview(a, d, p, width, height, now, &mut clock_rows),
        (Some(d), Page::Activity) => (activity(a, d, p, width), 0),
        (Some(d), Page::Trend) => (
            trend(
                a,
                d,
                p,
                width,
                height.saturating_sub(usize::from(height >= 8 && !a.inspecting)),
            ),
            0,
        ),
        (Some(d), Page::Models) => (breakdown(a, d, p, width, height), 0),
        (Some(d), Page::Diagnostics) => (diagnostics(a, d, p, width), 0),
        (_, Page::Settings) => (Vec::new(), 0),
    };
    if a.page == Page::Trend && !a.trend_account && height >= 8 && !a.inspecting {
        lines.insert(0, text("a App Server daily usage   i Model details", p.key));
    }
    // A slow first import, changed filter or damaged token index must not hide
    // the independently verified account reading.
    if a.page == Page::Summary && a.cfg.quota.online() && clock_rows.is_none() {
        clock_rows = Some(limits::online_details(a, p, width, now, &mut lines));
        if a.cfg.quota.account_usage {
            limits::account_details(a, p, width, now, &mut lines);
        }
    }
    let showing_logo = a.page == Page::Summary && logo_rows > 0;
    if showing_logo {
        match phase {
            Some(intro::Phase::Done) => {
                lines.drain(..logo_rows);
                if let Some(rows) = &mut clock_rows {
                    rows.start = rows.start.saturating_sub(logo_rows);
                    rows.end = rows.end.saturating_sub(logo_rows);
                }
            }
            Some(intro::Phase::Transition(t)) => {
                for line in &mut lines[..logo_rows] {
                    for span in &mut line.spans {
                        let fade = |color| {
                            super::palette::tint(
                                p.base,
                                None,
                                Style {
                                    fg: color,
                                    ..Style::default()
                                },
                                1. - t,
                            )
                            .and_then(|s| s.fg)
                        };
                        span.style.fg = fade(span.style.fg);
                        span.style.bg = fade(span.style.bg);
                        if span.style.fg.is_none() {
                            span.content = " ".into();
                        }
                    }
                }
            }
            _ => {}
        }
    }
    let pending =
        a.page == Page::Models && a.data.as_ref().is_none_or(|d| d.selection != a.selection);
    let visible_scroll = if pending {
        0
    } else {
        a.scroll = if compact || (a.page == Page::Trend && !a.inspecting) {
            0
        } else {
            a.scroll.min(lines.len().saturating_sub(height))
        };
        a.scroll
    };
    a.countdown_visible = clock_rows.is_some_and(|rows| {
        !rows.is_empty() && rows.end > a.scroll && rows.start < a.scroll + height
    }) && [a.quota.weekly, a.quota.short_term]
        .iter()
        .flatten()
        .any(|w| w.resets_at.is_some_and(|s| s > now));
    frame.render_widget(
        Paragraph::new(lines).scroll((visible_scroll as u16, 0)),
        area,
    );
    #[cfg(windows)]
    native_finish_layout(area, visible_scroll);
    let ui = &a.cfg.ui;
    let options = ui.logo_animation;
    if (showing_logo && phase.is_some_and(|phase| phase != intro::Phase::Hold))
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
    #[cfg(windows)]
    use ratatui::{Terminal, backend::TestBackend};
    use ratatui::{buffer::Buffer, widgets::Widget};

    #[test]
    fn visible_tabs_follow_navigation_order_and_accept_clicks() {
        use crossterm::event::{MouseButton, MouseEvent, MouseEventKind};
        use ratatui::{Terminal, backend::TestBackend};

        for width in [120, 72, 24] {
            let mut app = App::new(crate::config::Config::default(), false);
            app.page = Page::Activity;
            let mut terminal = Terminal::new(TestBackend::new(width, 18)).unwrap();
            terminal
                .draw(|frame| {
                    draw(frame, &mut app);
                })
                .unwrap();
            if width == 24 {
                assert_eq!(app.tab_hits.len(), 1);
                assert_eq!(app.tab_hits[0].1, Page::Activity);
                continue;
            }
            assert_eq!(
                app.tab_hits.iter().map(|hit| hit.1).collect::<Vec<_>>(),
                Page::TABS.map(|tab| tab.0),
            );
            let target = app.tab_hits[1].0;
            app.mouse(MouseEvent {
                kind: MouseEventKind::Down(MouseButton::Left),
                column: target.x,
                row: target.y,
                modifiers: crossterm::event::KeyModifiers::NONE,
            });
            assert_eq!(app.page, Page::Models);
        }
    }

    #[test]
    fn overview_columns_follow_rank_in_both_layouts() {
        let mut a = App::new(crate::config::Config::default(), false);
        a.page = Page::Summary;
        let p = Palette::resolved(&a.cfg.ui, false, "truecolor", false);
        let dir = tempfile::tempdir().unwrap();
        let home = crate::config::Home::at(dir.path().to_owned()).unwrap();
        let db = crate::db::writer(&home.database(&a.cfg).unwrap()).unwrap();
        let mut d = Dashboard::read(
            &db,
            &a.cfg,
            a.selection.clone(),
            "2026-10-04T12:00:00Z".parse().unwrap(),
        )
        .unwrap();
        for n in [0, 1, 8, 9, 16, 17] {
            d.model_ranking = (0..n)
                .map(|i| Row {
                    name: format!("name{i:02}"),
                    share: 1. / n as f64,
                    total: 100,
                    is_other: i == 16,
                })
                .collect();
            for legend in [false, true] {
                a.legend_below = legend;
                let lines = model_list(&a, &d, p, 92);
                for i in 0..n.min(16) {
                    let row = &lines[1 + i % 8];
                    assert!(
                        row.to_string().contains(&format!("▪ name{i:02}")),
                        "{row:?}"
                    );
                    let marker = row
                        .spans
                        .iter()
                        .filter(|s| s.content == "▪ ")
                        .nth(i / 8)
                        .unwrap();
                    assert_eq!(marker.style, p.model(i));
                    assert!(row.width() <= 92);
                }
                if n == 17 {
                    assert!(lines[0].to_string().contains("Other (rest)"));
                    assert_eq!(lines[0].spans.last().unwrap().style, p.model(16));
                }
                let narrow = model_list(&a, &d, p, 38);
                for i in 0..n.min(16) {
                    assert!(narrow[1 + i].to_string().contains(&format!("name{i:02}")));
                }
            }
        }
        a.legend_below = false;
        d.model_ranking.truncate(16);
        for (i, row) in d.model_ranking.iter_mut().take(16).enumerate() {
            row.total = 10_i64.pow(15 - i as u32);
        }
        for unit in Ui::UNITS {
            a.cfg.ui.units = unit.to_string();
            for width in [38, 60, 76, 92, 120] {
                let lines = model_list(&a, &d, p, width);
                let positions = |line: &Text| {
                    let value = line.to_string();
                    value
                        .match_indices('▆')
                        .map(|(i, _)| value[..i].width())
                        .collect::<Vec<_>>()
                };
                let bars = positions(&lines[1]);
                assert_eq!(bars.len(), if width < 60 { 1 } else { 2 });
                for line in &lines[1..] {
                    assert_eq!(positions(line), bars, "{unit} {width}: {line}");
                    assert!(line.width() <= width);
                }
            }
        }
    }

    #[test]
    fn narrow_overview_mix_names_the_selected_range() {
        use crate::{
            config::Home,
            dashboard::{Range, Selection},
        };

        let dir = tempfile::tempdir().unwrap();
        let home = Home::at(dir.path().to_owned()).unwrap();
        let cfg = home.init().unwrap();
        let db = crate::db::writer(&home.database(&cfg).unwrap()).unwrap();
        let selection = Selection::new(&cfg);
        let mut dashboard = Dashboard::read(
            &db,
            &cfg,
            selection,
            "2026-12-26T12:00:00Z".parse().unwrap(),
        )
        .unwrap();
        dashboard.model_ranking = [
            ("model-a", 40, 0.4),
            ("model-b", 30, 0.3),
            ("model-c", 15, 0.15),
        ]
        .into_iter()
        .map(|(name, total, share)| Row {
            name: name.into(),
            total,
            share,
            is_other: false,
        })
        .collect();
        let p = Palette::new(&cfg.ui);

        for (preset, expected) in [
            ("today", "Today"),
            ("24h", "24h"),
            ("week", "Week"),
            ("7d", "7 days"),
            ("month", "Month"),
            ("30d", "30 days"),
            ("year", "Year"),
            ("12m", "12 months"),
        ] {
            dashboard.selection.range =
                Range::Preset(Ui::RANGES.iter().position(|&key| key == preset).unwrap());
            for (width, height) in [(40, 3), (50, 1)] {
                let output = mix(&dashboard, p, width, height)
                    .iter()
                    .map(|line| {
                        line.spans
                            .iter()
                            .map(|span| span.content.as_ref())
                            .collect::<String>()
                    })
                    .collect::<Vec<_>>()
                    .join("\n");
                assert!(output.contains(expected), "{preset} {width}: {output}");
            }
        }
    }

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
            ("year", "2027  Monthly"),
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
    fn trend_displays_fiscal_year_bounds_with_hours() {
        let mut cfg = crate::config::Config::default();
        cfg.general.timezone = "Asia/Tokyo".parse().unwrap();
        cfg.general.year_start = "04-01 04:00".parse().unwrap();
        cfg.ui.range = "year".into();
        let mut a = App::new(cfg, false);
        a.page = Page::Trend;
        let dir = tempfile::tempdir().unwrap();
        let home = crate::config::Home::at(dir.path().to_owned()).unwrap();
        let db = crate::db::writer(&home.database(&a.cfg).unwrap()).unwrap();
        let d = Dashboard::read(
            &db,
            &a.cfg,
            a.selection.clone(),
            "2026-10-04T12:00:00Z".parse().unwrap(),
        )
        .unwrap();
        let lines = trend(&a, &d, Palette::new(&a.cfg.ui), 92, 32);
        assert!(lines.iter().any(|line| {
            line.to_string()
                .contains("2026/04/01 04:00 - 2027/04/01 04:00")
        }));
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
            ("24h", rollover, "07:00", "06:00", None),
            ("week", rollover, "Mon", "Sun", None),
            ("7d", rollover, "Sat", "Fri", None),
            ("30d", rollover, "03", "01", Some("2026/12–2027/01")),
            ("month", rollover, "01", "31", Some("2027/01")),
            ("year", rollover, "2027/01", "2027/12", None),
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
    fn range_pairs_use_fixed_windows_origins_and_granularities() {
        use crate::{
            config::Home,
            dashboard::{Range, Selection},
        };

        let dir = tempfile::tempdir().unwrap();
        let home = Home::at(dir.path().to_owned()).unwrap();
        let mut cfg = home.init().unwrap();
        cfg.general.timezone = "UTC".parse().unwrap();
        cfg.general.day_start = "06:00".parse().unwrap();
        cfg.general.week_start = "Tue 07:00".parse().unwrap();
        cfg.general.month_start = "15 08:00".parse().unwrap();
        cfg.general.year_start = "04-10 09:00".parse().unwrap();
        let db = crate::db::writer(&home.database(&cfg).unwrap()).unwrap();
        let now: Timestamp = "2026-08-20T14:35:00Z".parse().unwrap();
        for (preset, start, end, grain, buckets) in [
            (
                "today",
                "2026-08-20T06:00:00Z",
                "2026-08-21T06:00:00Z",
                Granularity::Hour,
                24,
            ),
            (
                "24h",
                "2026-08-19T15:00:00Z",
                "2026-08-20T15:00:00Z",
                Granularity::Hour,
                24,
            ),
            (
                "week",
                "2026-08-18T07:00:00Z",
                "2026-08-25T07:00:00Z",
                Granularity::Day,
                7,
            ),
            (
                "7d",
                "2026-08-14T00:00:00Z",
                "2026-08-21T00:00:00Z",
                Granularity::Day,
                7,
            ),
            (
                "month",
                "2026-08-15T08:00:00Z",
                "2026-09-15T08:00:00Z",
                Granularity::Day,
                31,
            ),
            (
                "30d",
                "2026-07-22T00:00:00Z",
                "2026-08-21T00:00:00Z",
                Granularity::Day,
                30,
            ),
            (
                "year",
                "2026-04-10T09:00:00Z",
                "2027-04-10T09:00:00Z",
                Granularity::Month,
                12,
            ),
            (
                "12m",
                "2025-09-01T00:00:00Z",
                "2026-09-01T00:00:00Z",
                Granularity::Month,
                12,
            ),
        ] {
            let mut selection = Selection::new(&cfg);
            selection.range =
                Range::Preset(Ui::RANGES.iter().position(|&key| key == preset).unwrap());
            let dashboard = Dashboard::read(&db, &cfg, selection, now).unwrap();
            assert_eq!(
                dashboard.window.start,
                start.parse::<Timestamp>().unwrap(),
                "{preset}"
            );
            assert_eq!(
                dashboard.window.end,
                end.parse::<Timestamp>().unwrap(),
                "{preset}"
            );
            assert!(
                dashboard.window.start <= now && now < dashboard.window.end,
                "{preset}"
            );
            assert_eq!(dashboard.grain, grain, "{preset}");
            assert_eq!(dashboard.series.len(), buckets, "{preset}");
            assert_eq!(
                dashboard.series.first().unwrap().start,
                dashboard.window.start
            );
            assert_eq!(dashboard.series.last().unwrap().end, dashboard.window.end);
            let expected_label = match preset {
                "today" => Some("2026/08/20 06:00 - 2026/08/21 06:00  Hourly"),
                "week" => Some("2026/08/18 07:00 - 2026/08/25 07:00  Daily"),
                "month" => Some("2026/08/15 08:00 - 2026/09/15 08:00  Daily"),
                "year" => Some("2026/04/10 09:00 - 2027/04/10 09:00  Monthly"),
                _ => None,
            };
            if let Some(expected) = expected_label {
                assert_eq!(period_label(&dashboard, true), expected, "{preset}");
            }
        }
    }

    #[test]
    fn overview_axis_suppresses_repeated_dst_labels() {
        use crate::{config::Home, dashboard::Selection};

        let dir = tempfile::tempdir().unwrap();
        let home = Home::at(dir.path().to_owned()).unwrap();
        let mut cfg = home.init().unwrap();
        cfg.general.timezone = "America/New_York".parse().unwrap();
        let db = crate::db::writer(&home.database(&cfg).unwrap()).unwrap();
        let dashboard = Dashboard::read(
            &db,
            &cfg,
            Selection::new(&cfg),
            "2024-11-03T18:00:00Z".parse().unwrap(),
        )
        .unwrap();
        assert_eq!(dashboard.series.len(), 25);
        let (_, ticks) = chart::overview_scale(&dashboard, 240, Palette::new(&cfg.ui)).unwrap();
        let axis = ticks.spans.iter().fold(String::new(), |mut text, span| {
            text.push_str(span.content.as_ref());
            text
        });
        assert_eq!(axis.matches("01:00").count(), 1);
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
                    Paragraph::new(chart::history(
                        &buckets,
                        &[],
                        3,
                        height as usize,
                        p,
                        selected,
                    ))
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

    #[test]
    fn activity_p95_interpolates_positive_days_only() {
        assert_eq!(activity_p95(vec![]), None);
        assert_eq!(activity_p95(vec![0]), None);
        assert_eq!(activity_p95(vec![7_000_000]), Some(7_000_000.0));
        assert_eq!(activity_p95(vec![1, 2]), Some(1.95));
        let mut totals = vec![4_000_000; 9];
        totals.push(20_000_000);
        totals.push(0);
        assert_eq!(activity_p95(totals), Some(12_800_000.0));
    }

    #[test]
    fn activity_threshold_matches_advance_to_the_upper_level() {
        let p95 = 12_800_000.0;
        assert_eq!(activity_level(3_199_999, p95), 0);
        assert_eq!(activity_level(3_200_000, p95), 1);
        assert_eq!(activity_level(6_399_999, p95), 1);
        assert_eq!(activity_level(6_400_000, p95), 2);
        assert_eq!(activity_level(9_599_999, p95), 2);
        assert_eq!(activity_level(9_600_000, p95), 3);

        let unrounded_p95 = 12_800_002.0;
        assert_eq!(activity_level(3_200_000, unrounded_p95), 0);
        assert_eq!(activity_level(3_200_001, unrounded_p95), 1);
        assert_eq!(activity_level(6_400_000, unrounded_p95), 1);
        assert_eq!(activity_level(6_400_001, unrounded_p95), 2);
        assert_eq!(activity_level(9_600_001, unrounded_p95), 2);
        assert_eq!(activity_level(9_600_002, unrounded_p95), 3);
        assert!(
            ACTIVITY_POSITIVE
                .iter()
                .flat_map(|symbol| symbol.chars())
                .all(|symbol| !symbol.is_ascii_digit())
        );
    }

    #[test]
    fn activity_layout_handles_every_start_weekday_and_wraps_whole_weeks() {
        for padding in 0usize..7 {
            let weeks = (padding + 364).div_ceil(7);
            assert_eq!(weeks, 52 + usize::from(padding > 0));
            assert_eq!(activity_chunks(padding, 364, 100), vec![(0, weeks)]);

            let chunks = activity_chunks(padding, 364, 9);
            assert_eq!(chunks.first().map(|chunk| chunk.0), Some(0));
            assert_eq!(chunks.last().map(|chunk| chunk.1), Some(weeks));
            assert!(chunks.iter().all(|(start, end)| end - start <= 5));
            assert!(chunks.windows(2).all(|pair| pair[0].1 == pair[1].0));

            let mut occupied = vec![None; weeks * 7];
            for day in 0..364 {
                assert_eq!(occupied[padding + day].replace(day), None);
            }
            assert!(occupied[..padding].iter().all(Option::is_none));
            assert!(occupied[padding..padding + 364].iter().all(Option::is_some));
            assert!(occupied[padding + 364..].iter().all(Option::is_none));
        }
    }

    #[test]
    fn activity_summary_wraps_without_losing_fields() {
        let value = "P95 16.40M | Thresholds 4.10M / 8.20M / 12.30M";
        let lines = activity_text_lines(value, Style::default(), 18);
        assert!(lines.len() > 1);
        assert!(lines.iter().all(|line| line.to_string().width() <= 18));
        assert_eq!(
            lines
                .iter()
                .map(ToString::to_string)
                .collect::<Vec<_>>()
                .join(" "),
            value
        );
    }

    #[test]
    fn activity_labels_do_not_overlap_or_truncate() {
        let mut line = vec![' '; 9];
        place_activity_label(&mut line, 0, "2025");
        place_activity_label(&mut line, 1, "2026");
        place_activity_label(&mut line, 5, "Jan");
        place_activity_label(&mut line, 8, "Dec");
        assert_eq!(line.into_iter().collect::<String>(), "2025 Jan ");
    }

    #[test]
    fn activity_month_labels_mark_a_boundary_in_its_week() {
        let keys = ["2026-01", "2026-01", "2026-02", "2026-02"].map(str::to_owned);
        let labels = ["Jan", "Jan", "Feb", "Feb"].map(str::to_owned);
        assert_eq!(
            activity_label_columns(&keys, &labels, 5, 0, 2),
            vec![(0, "Jan".to_owned()), (1, "Feb".to_owned())]
        );
    }

    #[cfg(windows)]
    #[test]
    fn activity_peak_day_uses_the_last_recorded_tie_in_the_summary_timezone() {
        let mut app = native_sample_app();
        app.cfg.ui.units = "exact".into();
        app.data.as_mut().unwrap().summary.timezone =
            "America/Los_Angeles".parse().expect("valid test time zone");
        let bucket = |day: i64, total, events| {
            let start =
                Timestamp::UNIX_EPOCH + Duration::from_hours(12) + Duration::from_hours(day * 24);
            Bucket {
                start,
                end: start + Duration::from_hours(24),
                total,
                events,
            }
        };
        let mut output = |days| {
            app.data.as_mut().unwrap().activity_days = days;
            activity(
                &app,
                app.data.as_ref().unwrap(),
                Palette::new(&app.cfg.ui),
                80,
            )
            .iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>()
            .join("\n")
        };

        let positive = output(vec![
            bucket(0, 9, 1),
            bucket(1, 9, 1),
            bucket(2, 4, 1),
            bucket(3, 99, 0),
        ]);
        assert!(positive.contains("3 days with records | 3 positive days | Peak 9 tokens"));
        assert!(positive.contains("P95 9 | Thresholds 2 / 5 / 7"));
        assert!(positive.contains("Peak day 1970-01-02"));

        let zero = output(vec![bucket(0, 0, 1), bucket(1, 0, 1), bucket(2, 0, 0)]);
        assert!(zero.contains("2 days with records | 0 positive days | Peak 0 tokens"));
        assert!(zero.contains("P95 n/a (no positive records)"));
        assert!(zero.contains("Peak day 1970-01-02"));

        let missing = output(vec![bucket(0, 10, 0), bucket(1, 10, 0)]);
        assert!(missing.contains("0 days with records | 0 positive days | Peak 0 tokens"));
        assert!(missing.contains("P95 n/a (no positive records)"));
        assert!(!missing.contains("Peak day"));
    }

    #[cfg(windows)]
    fn render_native(
        app: &mut App,
        generation: u64,
        width: u16,
        height: u16,
        cell: (i32, i32),
        dpi: u32,
    ) -> (Buffer, Option<NativeFrame>) {
        let scope = native_scope(generation, cell, dpi);
        let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
        terminal
            .draw(|frame| {
                draw_phase(frame, app, None);
            })
            .unwrap();
        (terminal.backend().buffer().clone(), scope.finish())
    }

    #[cfg(windows)]
    fn collect_native(
        app: &mut App,
        generation: u64,
        width: u16,
        height: u16,
        cell: (i32, i32),
        dpi: u32,
    ) -> Option<NativeFrame> {
        render_native(app, generation, width, height, cell, dpi).1
    }

    #[cfg(windows)]
    fn native_sample_app() -> App {
        let temp = tempfile::tempdir().unwrap();
        let home = crate::config::Home::at(temp.path().to_owned()).unwrap();
        let mut cfg = crate::config::Config::default();
        cfg.collectors.codex.enabled = false;
        cfg.collectors.claude_code.enabled = false;
        crate::scan::scan(&home, &cfg, false).unwrap();
        let mut app = App::new(cfg, false);
        app.selection.activity = true;
        app.data = Some(crate::tui::snapshot(&home, &app.cfg, app.selection.clone()).unwrap());
        app.desktop_colors = true;
        app
    }

    #[cfg(windows)]
    #[test]
    fn native_collector_uses_one_generated_demand_model_and_one_input_scan() {
        let mut cfg = crate::config::Config::default();
        cfg.quota.enabled = true;
        let mut app = App::new(cfg, false);
        app.page = Page::Demand;
        app.desktop_colors = true;
        let now = Timestamp::now().as_second();
        app.quota.captured_at = Some(now - 60);
        app.quota.weekly = Some(crate::quota::Window {
            used_percent: Some(40),
            window_duration_mins: Some(10080),
            resets_at: Some(now + 3600),
        });
        app.quota.short_term = Some(crate::quota::Window {
            used_percent: Some(20),
            window_duration_mins: Some(300),
            resets_at: Some(now + 1800),
        });

        let _ = native_take_test_counts();
        let (body, frame) = render_native(&mut app, 7, 80, 24, (7, 14), 96);
        let frame = frame.unwrap();
        assert_eq!(
            native_take_test_counts(),
            NativeTestCounts {
                demand_scans: 2,
                demand_models: 2,
                ..NativeTestCounts::default()
            }
        );
        let output = crate::tui::plain(&body);
        assert!(output.contains("7d usage (%)") && output.contains("5h usage (%)"));
        assert_eq!(frame.overlays.len(), 2);
        for (overlay, duration) in frame.overlays.iter().zip([604800, 18000]) {
            let NativeOverlay::Demand { model, .. } = overlay else {
                panic!("missing demand overlay")
            };
            assert_eq!(model.ended_at - model.started_at, duration);
            assert!(model.grid.len() >= if duration == 604800 { 14 } else { 5 });
        }
        assert!(
            frame
                .overlays
                .iter()
                .all(|overlay| matches!(overlay, NativeOverlay::Demand { .. }))
        );
    }

    #[cfg(windows)]
    #[test]
    fn native_collector_discards_every_non_graph_and_stale_generation_branch() {
        let empty_scope = native_scope(1, (7, 14), 96);
        NATIVE_COLLECTOR.with(|slot| {
            let collector = slot.borrow();
            let collector = collector.as_ref().unwrap();
            assert!(collector.layout.is_none());
            assert!(collector.pending.is_empty());
        });
        drop(empty_scope);
        NATIVE_COLLECTOR.with(|slot| assert!(slot.borrow().is_none()));

        let mut no_data = App::new(crate::config::Config::default(), false);
        no_data.page = Page::Activity;
        let (body, frame) = render_native(&mut no_data, 2, 96, 26, (7, 14), 96);
        assert!(frame.is_none());
        assert!(crate::tui::plain(&body).contains("Loading usage"));

        let mut app = native_sample_app();
        app.page = Page::Activity;
        let (activity_body, activity_frame) = render_native(&mut app, 3, 96, 40, (7, 14), 96);
        assert!(activity_frame.is_some());
        let activity_output = crate::tui::plain(&activity_body);
        assert!(activity_output.contains("Local token activity"));
        app.page = Page::Models;
        let (body, frame) = render_native(&mut app, 4, 96, 40, (7, 14), 96);
        assert!(frame.is_none());
        let models_output = crate::tui::plain(&body);
        assert_ne!(models_output, activity_output);
        assert!(!models_output.contains("Local token activity"));

        app.page = Page::Settings;
        let (body, frame) = render_native(&mut app, 5, 96, 26, (7, 14), 96);
        assert!(frame.is_none());
        assert!(crate::tui::plain(&body).contains("Settings"));

        app.page = Page::Activity;
        let (body, frame) = render_native(&mut app, 6, 10, 2, (7, 14), 96);
        assert!(frame.is_none());
        assert!(crate::tui::plain(&body).contains("Resize"));

        let mode_scope = native_scope(7, (7, 14), 96);
        let mut terminal = Terminal::new(TestBackend::new(40, 8)).unwrap();
        terminal
            .draw(|frame| {
                frame.render_widget(
                    Paragraph::new(crate::tui::desktop::compact(&app, 7, false))
                        .wrap(ratatui::widgets::Wrap { trim: true }),
                    frame.area(),
                );
            })
            .unwrap();
        assert!(mode_scope.finish().is_none());
        let mode_output = crate::tui::plain(terminal.backend().buffer());
        assert_ne!(mode_output, activity_output);
        assert!(!mode_output.contains("Local token activity"));

        let stale = native_scope(8, (7, 14), 96);
        let current = native_scope(9, (7, 14), 96);
        assert!(stale.finish().is_none());
        assert!(current.finish().is_none());
    }

    #[cfg(windows)]
    #[test]
    fn activity_collection_counts_once_scrolls_and_reuses_only_matching_motion_frames() {
        let mut app = native_sample_app();
        app.page = Page::Activity;
        app.data.as_mut().unwrap().activity_days.push(Bucket {
            start: Timestamp::UNIX_EPOCH,
            end: Timestamp::UNIX_EPOCH + Duration::from_hours(24),
            total: 1,
            events: 1,
        });
        let expected_cells = app.data.as_ref().unwrap().activity_days.len();
        let _ = native_take_test_counts();
        let frame = collect_native(&mut app, 10, 80, 12, (7, 14), 96).unwrap();
        assert_eq!(
            native_take_test_counts(),
            NativeTestCounts {
                activity_scans: 1,
                activity_models: 1,
                ..NativeTestCounts::default()
            }
        );
        assert!(frame.matches(10, (7, 14), 96));
        assert!(!frame.matches(11, (7, 14), 96));
        assert_eq!(frame.overlays.len(), 1);
        let NativeOverlay::Activity { cells, .. } = &frame.overlays[0] else {
            panic!("activity page did not collect an activity overlay");
        };
        assert_eq!(cells.len(), expected_cells);
        let first_y = cells[0].fallback_y;

        app.scroll = 3;
        let scrolled = collect_native(&mut app, 11, 80, 12, (7, 14), 96).unwrap();
        assert_eq!(
            native_take_test_counts(),
            NativeTestCounts {
                activity_scans: 1,
                activity_models: 1,
                ..NativeTestCounts::default()
            }
        );
        let NativeOverlay::Activity { cells, .. } = &scrolled.overlays[0] else {
            panic!("scrolled activity page lost its overlay");
        };
        assert_eq!(cells.len(), expected_cells);
        assert_eq!(cells[0].fallback_y, first_y - 3);

        app.page = Page::Settings;
        assert!(collect_native(&mut app, 12, 80, 12, (7, 14), 96).is_none());
        assert_eq!(native_take_test_counts(), NativeTestCounts::default());
    }

    #[cfg(windows)]
    #[test]
    fn activity_native_pitch_wraps_narrow_weeks_without_label_or_fallback_overlap() {
        let mut app = native_sample_app();
        app.page = Page::Activity;
        let days = &mut app.data.as_mut().unwrap().activity_days;
        days.clear();
        for day in 0_i64..90 {
            let start = Timestamp::UNIX_EPOCH + Duration::from_hours(day * 24);
            days.push(Bucket {
                start,
                end: start + Duration::from_hours(24),
                total: day + 1,
                events: 1,
            });
        }
        let _ = native_take_test_counts();
        for (dpi, cell) in [
            (96, (7, 14)),
            (96, (8, 17)),
            (96, (11, 25)),
            (120, (10, 22)),
            (120, (13, 30)),
            (144, (10, 21)),
            (192, (14, 28)),
        ] {
            for width in [18, 80] {
                let (body, frame) = render_native(
                    &mut app,
                    u64::from(dpi) + u64::from(width),
                    width,
                    120,
                    cell,
                    dpi,
                );
                let output = crate::tui::plain(&body);
                assert!(
                    output.contains("1970")
                        && output.contains("Jan")
                        && output.contains("Feb")
                        && output.contains("Mar"),
                    "{dpi} DPI, cell {cell:?}, width {width}: {output}"
                );
                let frame = frame.unwrap();
                let NativeOverlay::Activity {
                    clip,
                    metrics,
                    cells,
                    labels,
                    ..
                } = &frame.overlays[0]
                else {
                    panic!("missing activity overlay");
                };
                let scale = f64::from(dpi) / 96.0;
                assert!((10.0..=14.0).contains(&(f64::from(metrics.side_px) / scale)));
                assert!((2.0..=3.0).contains(&(f64::from(metrics.gap_px) / scale)));
                assert_eq!(metrics.pitch_px, metrics.side_px + metrics.gap_px);
                assert_eq!(cells.len(), 90);
                assert_eq!(
                    labels.len(),
                    cells
                        .iter()
                        .map(|cell| cell.base_y)
                        .collect::<std::collections::HashSet<_>>()
                        .len()
                        * 7
                );
                for label in labels {
                    let weekday = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"]
                        .iter()
                        .position(|weekday| *weekday == label.text)
                        .unwrap();
                    assert_eq!(label.y_offset_px, weekday as i32 * metrics.pitch_px);
                    assert_eq!(label.fallback_y, label.base_y + weekday as i32);
                    assert!(cells.iter().any(|cell| {
                        cell.base_y == label.base_y && cell.y_offset_px == label.y_offset_px
                    }));
                }
                let positions = cells
                    .iter()
                    .map(|cell| (cell.fallback_x, cell.fallback_y))
                    .collect::<std::collections::HashSet<_>>();
                assert_eq!(positions.len(), cells.len());
                assert!(cells.iter().all(|cell| {
                    cell.fallback_x >= clip.x
                        && cell.fallback_x < clip.x + clip.width
                        && ((cell.base_x * frame.cell.0 + cell.x_offset_px)
                            - cell.fallback_x * frame.cell.0)
                            .abs()
                            * 2
                            <= frame.cell.0
                }));
                for (index, left) in cells.iter().enumerate() {
                    let left_rect = (
                        left.base_x * frame.cell.0 + left.x_offset_px,
                        left.base_y * frame.cell.1 + left.y_offset_px,
                    );
                    for right in &cells[index + 1..] {
                        let right_rect = (
                            right.base_x * frame.cell.0 + right.x_offset_px,
                            right.base_y * frame.cell.1 + right.y_offset_px,
                        );
                        assert!(
                            left_rect.0 + metrics.side_px <= right_rect.0
                                || right_rect.0 + metrics.side_px <= left_rect.0
                                || left_rect.1 + metrics.side_px <= right_rect.1
                                || right_rect.1 + metrics.side_px <= left_rect.1
                        );
                    }
                }
                if width == 18 {
                    let first_x = cells.iter().map(|cell| cell.fallback_x).min().unwrap();
                    assert!(
                        cells
                            .iter()
                            .filter(|cell| cell.fallback_x == first_x)
                            .map(|cell| cell.base_y)
                            .collect::<std::collections::HashSet<_>>()
                            .len()
                            > 1
                    );
                }
            }
        }
        let _ = native_take_test_counts();
    }
}
