use super::{Bucket, Dashboard, Granularity, Line, Modifier, Palette, Span, Style, Text};
use crate::config::Ui;
use jiff::SignedDuration as Duration;

pub(super) fn meter(share: f64, width: usize, p: Palette, tone: Style) -> [Span<'static>; 2] {
    let fill = if share <= 0. || width == 0 {
        0
    } else {
        ((share * width as f64).round() as usize).clamp(1, width)
    };
    let (solid, track) = if p.ascii {
        (p.model_marker(), ".")
    } else {
        ("▆", "▁")
    };
    [
        Span::styled(solid.repeat(fill), tone),
        Span::styled(track.repeat(width - fill), p.border),
    ]
}

fn slot(width: usize, count: usize, i: usize) -> usize {
    width * (i + 1) / count - width * i / count
}

pub(super) fn history(
    buckets: &[Bucket],
    model_series: &[Vec<i64>],
    width: usize,
    height: usize,
    p: Palette,
    selected: Option<usize>,
) -> Vec<Text> {
    let height = height.min(8);
    let n = width.min(buckets.len());
    if n == 0 || height == 0 {
        return Vec::new();
    }
    let boundary = |i: usize| i * buckets.len() / n;
    let columns: Vec<_> = (0..n)
        .map(|i| {
            // Merge buckets by rank before scaling. Index 16 is the aggregate Other.
            let mut layers = [0_i64; 17];
            let range = boundary(i)..boundary(i + 1);
            let total = buckets[range.clone()]
                .iter()
                .fold(0_i64, |sum, bucket| sum.saturating_add(bucket.total));
            for row in model_series.get(range).unwrap_or_default() {
                for (sum, value) in layers.iter_mut().zip(row) {
                    *sum = sum.saturating_add(*value);
                }
            }
            (total, layers)
        })
        .collect();
    let peak = columns
        .iter()
        .map(|(total, _)| *total)
        .max()
        .unwrap_or(0)
        .max(1);
    let mut lines = vec![Line::default(); height];
    for (i, (total, layers)) in columns.into_iter().enumerate() {
        let chosen = selected.is_some_and(|k| (boundary(i)..boundary(i + 1)).contains(&k));
        let cols = slot(width, n, i);
        let size = cols.saturating_sub((cols / 4).max(1)).clamp(1, 9);
        let pad = (cols - size) / 2;
        let scaled = |value: i64, steps: usize| {
            ((i128::from(value) * steps as i128 + i128::from(peak / 2)) / i128::from(peak)) as usize
        };
        let units = height * 2;
        let filled = scaled(total, units);
        let mut ranks = [0; 16];
        let mut sum = 0_i64;
        let mut start = 0;
        // Round cumulative boundaries once. Tiny layers may have no visible half-cell.
        for (rank, value) in layers.into_iter().enumerate() {
            sum = sum.saturating_add(value);
            let end = scaled(sum, units).min(filled);
            ranks[start..end].fill(rank);
            start = end;
        }
        for (y, line) in lines.iter_mut().rev().enumerate() {
            let bottom = y * 2;
            let (token, mut tone) = if p.ascii || p.base.fg.is_none() {
                let levels = if p.ascii {
                    [".", ":", "-", "=", "+", "*", "#", "%", "@"]
                } else {
                    ["·", "▁", "▂", "▃", "▄", "▅", "▆", "▇", "█"]
                };
                let level = scaled(total, height * 8).saturating_sub(y * 8).min(8);
                if level == 0 {
                    (if y == 0 { levels[0] } else { " " }, p.muted)
                } else {
                    (levels[level], p.accent)
                }
            } else if bottom >= filled {
                (if y == 0 { "·" } else { " " }, p.muted)
            } else {
                let lower = p.model(ranks[bottom]);
                let upper = p.model(ranks[bottom + 1]);
                if bottom + 1 == filled {
                    ("▄", lower)
                } else if lower == upper {
                    ("█", lower)
                } else {
                    (
                        "▄",
                        Style {
                            bg: upper.fg,
                            ..lower
                        },
                    )
                }
            };
            if chosen && y == 0 {
                tone = tone.add_modifier(Modifier::UNDERLINED);
            }
            // A two-colour background must not spill into the inter-bar gap.
            if pad > 0 {
                line.push_span(Span::styled(" ".repeat(pad), p.base));
            }
            line.push_span(Span::styled(token.repeat(size), tone));
            if cols > size + pad {
                line.push_span(Span::styled(" ".repeat(cols - size - pad), p.base));
            }
        }
    }
    lines
}

pub(super) fn scale(d: &Dashboard, width: usize, p: Palette) -> Option<Text> {
    trend_scale(d, width, p, None)
}

pub(super) fn trend_scale(
    d: &Dashboard,
    width: usize,
    p: Palette,
    selected: impl Into<Option<usize>>,
) -> Option<Text> {
    let format = match d.grain {
        Granularity::Hour => "%H:%M",
        Granularity::Month => "%Y-%m",
        _ => "%m/%d",
    };
    axis(d, width, p, format, selected.into())
}

pub(super) fn overview_scale(
    d: &Dashboard,
    width: usize,
    p: Palette,
) -> Option<(Option<Text>, Text)> {
    let crate::dashboard::Range::Preset(index) = d.selection.range else {
        return None;
    };
    let preset = Ui::RANGES[index];
    let format = match preset {
        "today" | "24h" => "%H:%M",
        "week" | "7d" => "%a",
        "month" | "30d" if d.grain == Granularity::Day => "%d",
        "year" | "12m" => "%Y/%m",
        _ => return None,
    };
    let ticks = axis(d, width, p, format, None)?;
    let tz = &d.summary.timezone;
    let month = (preset == "30d").then(|| {
        let start_month = tz.local(d.window.start).strftime("%Y/%m").to_string();
        let end = d.window.end - Duration::from_millis(1);
        let end_month = tz.local(end).strftime("%Y/%m").to_string();
        let label = if start_month == end_month {
            start_month
        } else {
            format!("{start_month}–{end_month}")
        };
        Line::styled(label, p.muted)
    });
    Some((month, ticks))
}

fn axis(
    d: &Dashboard,
    width: usize,
    p: Palette,
    format: &str,
    selected: Option<usize>,
) -> Option<Text> {
    let n = width.min(d.series.len());
    if n == 0 {
        return None;
    }

    let tz = &d.summary.timezone;
    let mut cells = vec![' '; width];
    let center = |i| width * i / n + (slot(width, n, i) - 1) / 2;
    // The containing column follows history's floor-divided group boundaries.
    if let Some(index) = selected.filter(|&k| k < d.series.len()) {
        let column = ((index + 1) * n).div_ceil(d.series.len()) - 1;
        cells[center(column)] = '^';
    }
    let mut shown = Vec::new();
    let last = n - 1;
    // Keep both endpoints when the labels fit, following the bar groups in history().
    for i in [0, last].into_iter().chain(1..last) {
        let bucket = &d.series[i * d.series.len() / n];
        let label = tz.local(bucket.start).strftime(format).to_string();
        if label.len() > width || shown.contains(&label) {
            continue;
        }
        let start = center(i)
            .saturating_sub(label.len() / 2)
            .min(width - label.len());
        let end = start + label.len();
        if cells[start.saturating_sub(1)..(end + 1).min(width)]
            .iter()
            .all(|&cell| cell == ' ')
        {
            for (cell, value) in cells[start..end].iter_mut().zip(label.chars()) {
                *cell = value;
            }
            shown.push(label);
        }
    }
    Some(Line::styled(cells.into_iter().collect::<String>(), p.muted))
}

#[cfg(test)]
mod tests {
    use super::*;
    use jiff::Timestamp;
    use ratatui::{
        buffer::Buffer,
        layout::Rect,
        style::Color,
        widgets::{Paragraph, Widget},
    };

    fn draw(
        layers: &[Vec<i64>],
        width: u16,
        height: u16,
        p: Palette,
        selected: Option<usize>,
    ) -> Buffer {
        let buckets = layers
            .iter()
            .map(|values| Bucket {
                start: Timestamp::UNIX_EPOCH,
                end: Timestamp::UNIX_EPOCH,
                total: values.iter().sum(),
                events: 1,
            })
            .collect::<Vec<_>>();
        let area = Rect::new(0, 0, width, height);
        let mut screen = Buffer::empty(area);
        Paragraph::new(history(
            &buckets,
            layers,
            width.into(),
            height.into(),
            p,
            selected,
        ))
        .render(area, &mut screen);
        screen
    }

    #[test]
    fn ranks_match_legend_across_palette_depths_and_other_never_wraps() {
        for (theme, first, last, other) in [
            ("dark", 0x7bb1ff, 0xe5c98a, 0xb2afd3),
            ("light", 0x204da3, 0x70541f, 0x4d4868),
        ] {
            let ui = Ui {
                theme: theme.into(),
                ..Ui::default()
            };
            let p = Palette::resolved(&ui, false, "truecolor", false);
            assert_eq!(p.model_marker(), "▪");
            for (index, expected) in [(0, first), (15, last), (16, other), (49, other)] {
                assert_eq!(p.model(index).fg, Some(Color::from_u32(expected)));
            }
            for depth in ["truecolor", "256"] {
                let p = Palette::resolved(&ui, false, depth, false);
                let rows = (0..17)
                    .map(|i| {
                        let mut row = vec![0; 17];
                        row[i] = 50;
                        row
                    })
                    .collect::<Vec<_>>();
                let b = draw(&rows, 17, 1, p, None);
                for i in 0..17 {
                    let color = b[(i, 0)].fg;
                    assert_eq!(Some(color), p.model(i.into()).fg);
                    assert_eq!(matches!(color, Color::Indexed(_)), depth == "256");
                    assert!((0..i).all(|j| b[(j, 0)].fg != color));
                }
            }
            let low = Palette::resolved(&ui, false, "16", false);
            assert_eq!(low.model(16), low.muted);
            assert_eq!(low.model_marker(), "▪");
            assert!(!matches!(
                low.model(5).fg,
                Some(Color::Rgb(..) | Color::Indexed(_))
            ));
        }
    }

    #[test]
    fn overview_and_trend_preserve_rank_reversals_and_half_cell_boundaries() {
        let layers = [vec![20, 80], vec![90, 10], vec![25, 25], vec![1, 0]];
        let p = Palette::resolved(&Ui::default(), false, "truecolor", false);
        let short = draw(&layers, 4, 1, p, None);
        assert_eq!(Some(short[(0, 0)].fg), p.model(1).fg);
        assert_eq!(Some(short[(1, 0)].fg), p.model(0).fg);
        assert_eq!(short[(2, 0)].symbol(), "▄");
        assert_eq!(short[(3, 0)].symbol(), "·");
        let overview = draw(&layers, 4, 8, p, None);
        // 20 / 100 of 16 half-cells rounds to 3, 90 / 100 to 14.
        for (x, bottom, filled) in [(0, 3, 16), (1, 14, 16), (2, 4, 8), (3, 0, 0)] {
            for unit in 0..16 {
                let cell = &overview[(x, 7 - unit / 2)];
                let expected = if unit < bottom {
                    p.model(0).fg
                } else if unit < filled {
                    p.model(1).fg
                } else {
                    None
                };
                let actual = match (cell.symbol(), unit % 2) {
                    ("█", _) | ("▄", 0) => Some(cell.fg),
                    ("▄", 1) if Some(cell.bg) != p.base.bg => Some(cell.bg),
                    _ => None,
                };
                assert_eq!(actual, expected, "bar {x}, half-cell {unit}");
            }
            let trend = draw(&layers, 4, 8, p, Some(x.into()));
            for (a, b) in overview.content().iter().zip(trend.content()) {
                assert_eq!((a.symbol(), a.fg, a.bg), (b.symbol(), b.fg, b.bg));
            }
            assert!(trend[(x, 7)].modifier.contains(Modifier::UNDERLINED));
        }
    }

    #[test]
    fn narrow_chart_sums_by_rank_and_does_not_color_padding() {
        let p = Palette::resolved(&Ui::default(), false, "truecolor", false);
        let b = draw(
            &[vec![100, 0], vec![0, 100], vec![0, 40], vec![0, 60]],
            2,
            1,
            p,
            Some(1),
        );
        assert_eq!(b[(0, 0)].symbol(), "▄");
        assert_eq!(Some(b[(0, 0)].fg), p.model(0).fg);
        assert_eq!(Some(b[(0, 0)].bg), p.model(1).fg);
        assert!(b[(0, 0)].modifier.contains(Modifier::UNDERLINED));
        assert_eq!(b[(1, 0)].symbol(), "▄");
        assert_eq!(Some(b[(1, 0)].fg), p.model(1).fg);
        assert_eq!(Some(b[(1, 0)].bg), p.base.bg);
        let wide = draw(&[vec![i64::MAX / 2, i64::MAX / 2]], 12, 1, p, None);
        assert_eq!(Some(wide[(0, 0)].bg), p.base.bg);
        assert_eq!(Some(wide[(1, 0)].bg), p.model(1).fg);
        assert_eq!(Some(wide[(10, 0)].bg), p.base.bg);
    }

    #[test]
    fn ascii_and_monochrome_render_total_height() {
        let layers = [vec![25, 25], vec![60, 40]];
        for (ascii, symbols) in [(true, ["+", "@"]), (false, ["▄", "█"])] {
            let p = Palette::resolved(&Ui::default(), ascii, "truecolor", true);
            let b = draw(&layers, 2, 1, p, None);
            assert_eq!(p.model_marker(), if ascii { "#" } else { "▪" });
            for i in [0u16, 1] {
                assert_eq!(b[(i, 0)].symbol(), symbols[usize::from(i)]);
                assert_eq!(b[(i, 0)].fg, Color::Reset);
            }
        }
    }

    #[test]
    fn trend_axis_tracks_the_selected_group_at_all_widths() {
        use crate::{config::Home, dashboard::Selection};
        let dir = tempfile::tempdir().unwrap();
        let home = Home::at(dir.path().to_owned()).unwrap();
        let mut cfg = home.init().unwrap();
        cfg.general.timezone = "UTC".parse().unwrap();
        let db = crate::db::writer(&home.database(&cfg).unwrap()).unwrap();
        let d = Dashboard::read(
            &db,
            &cfg,
            Selection::new(&cfg),
            "2026-10-01T04:00:00Z".parse().unwrap(),
        )
        .unwrap();
        let p = Palette::new(&cfg.ui);
        assert_eq!(d.series.len(), 24);
        for (width, selected, x) in [
            (1, 0, 0),
            (5, 3, 0),
            (5, 4, 1),
            (5, 23, 4),
            (48, 23, 46),
            (144, 1, 8),
        ] {
            let line = trend_scale(&d, width, p, selected).unwrap().to_string();
            assert_eq!(line.len(), width);
            assert_eq!(line.find('^'), Some(x));
            assert_eq!(line.matches('^').count(), 1);
        }
    }
}
