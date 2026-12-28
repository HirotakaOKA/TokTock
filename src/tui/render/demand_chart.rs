use super::{Palette, Span, Text, text};
use crate::{clock::Zone, quota::DemandChart};
use jiff::Timestamp;
use unicode_width::UnicodeWidthStr;

fn clock(at: i64, zone: &Zone) -> String {
    Timestamp::from_second(at)
        .ok()
        .map(|t| zone.local(t).strftime("%m/%d %H:%M").to_string())
        .unwrap_or_else(|| "unknown".into())
}

pub(super) fn wrapped(value: &str, width: usize, p: Palette) -> Vec<Text> {
    let mut lines = Vec::new();
    let mut row = String::new();
    for word in value.split_whitespace() {
        if !row.is_empty() && row.width() + 1 + word.width() > width {
            lines.push(text(std::mem::take(&mut row), p.muted));
        }
        if !row.is_empty() {
            row.push(' ');
        }
        row.push_str(word);
    }
    if !row.is_empty() {
        lines.push(text(row, p.muted));
    }
    lines
}

const HEIGHT: usize = 5;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(in crate::tui) struct PlotPoint {
    pub x: f64,
    pub y: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub(in crate::tui) struct PlotModel {
    pub grid: Vec<(f64, bool)>,
    pub started_at: i64,
    pub ended_at: i64,
    pub observed: Vec<Vec<PlotPoint>>,
    pub singles: Vec<PlotPoint>,
    pub projection: Option<(PlotPoint, PlotPoint)>,
    pub now: f64,
    pub latest: Option<(i64, f64)>,
}

impl PlotModel {
    #[cfg(test)]
    fn from_chart(chart: &DemandChart) -> Option<Self> {
        Self::with_cycle(chart, None)
    }

    fn with_cycle(chart: &DemandChart, cycle: Option<(i64, i64)>) -> Option<Self> {
        let mut started_at = None;
        let mut latest = None;
        let mut raw = Vec::with_capacity(chart.segments.len());
        for segment in &chart.segments {
            let mut path = Vec::with_capacity(segment.len());
            for sample in segment {
                started_at = Some(started_at.map_or(sample.at, |at: i64| at.min(sample.at)));
                if latest.is_none_or(|(at, _)| sample.at >= at) {
                    latest = Some((sample.at, sample.used));
                }
                path.push((sample.at, sample.used));
            }
            raw.push(path);
        }
        let started_at = started_at?;
        let ended_at = chart
            .projection
            .map_or(chart.now, |(_, end)| end.at.max(chart.now));
        let (started_at, ended_at) = cycle.unwrap_or((started_at, ended_at));
        let span = ended_at.saturating_sub(started_at) as f64;
        let x = |at: i64| {
            if span <= 0.0 {
                0.0
            } else {
                (at.saturating_sub(started_at) as f64 / span).clamp(0.0, 1.0)
            }
        };
        let point = |at: i64, used: f64| PlotPoint {
            x: x(at),
            y: (used / 100.0).clamp(0.0, 1.0),
        };
        let mut observed = Vec::new();
        let mut singles = Vec::new();
        for path in raw {
            let path = path
                .into_iter()
                .map(|(at, used)| point(at, used))
                .collect::<Vec<_>>();
            if let [single] = path.as_slice() {
                singles.push(*single);
            } else if !path.is_empty() {
                observed.push(path);
            }
        }
        Some(Self {
            grid: Vec::new(),
            started_at,
            ended_at,
            observed,
            singles,
            projection: chart
                .projection
                .map(|(from, to)| (point(from.at, from.used), point(to.at, to.used))),
            now: x(chart.now),
            latest,
        })
    }
}

// Both renderers use elapsed seconds for geometry and local time for ticks.
fn axis(model: &mut PlotModel, zone: &Zone, cols: usize) -> (Vec<char>, String) {
    let span = model.ended_at - model.started_at;
    let weekly = span == 7 * 86400;
    let mut marks = vec![' '; cols];
    let mut labels = vec![' '; cols];
    let mut free = 0;
    let mut tick = Timestamp::from_second(model.started_at).expect("validated cycle");
    while tick.as_second() <= model.ended_at {
        let time = zone.local(tick);
        if zone.elapsed_hour(tick).is_zero() && (!weekly || matches!(time.hour(), 0 | 12)) {
            let major = !weekly || time.hour() == 0;
            let x = (tick.as_second() - model.started_at) as f64 / span as f64;
            model.grid.push((x, major));
            let col = dot_coordinates(PlotPoint { x, y: 0.0 }, cols).0 / 2;
            if major {
                marks[col] = '┊';
                let label = time
                    .strftime(if weekly { "%m/%d" } else { "%H:%M" })
                    .to_string();
                let start = col.saturating_sub(2).min(cols - 5);
                if start >= free {
                    for (i, ch) in label.chars().enumerate() {
                        labels[start + i] = ch;
                    }
                    free = start + 6;
                }
            } else if marks[col] == ' ' {
                marks[col] = '┆';
            }
        }
        let Ok(next) = zone.next_hour(tick) else {
            break;
        };
        tick = next;
    }
    (marks, labels.into_iter().collect())
}

fn dot_coordinates(point: PlotPoint, cols: usize) -> (usize, usize) {
    let x = (point.x * (cols * 2 - 1) as f64).round() as usize;
    let y = ((1.0 - point.y) * (HEIGHT * 4 - 1) as f64).round() as usize;
    (x, y)
}

fn set_dot(cells: &mut [Vec<u8>], x: usize, y: usize) {
    let bit = match (x % 2, y % 4) {
        (0, 0) => 0,
        (0, 1) => 1,
        (0, 2) => 2,
        (0, 3) => 6,
        (1, 0) => 3,
        (1, 1) => 4,
        (1, 2) => 5,
        (1, 3) => 7,
        _ => unreachable!(),
    };
    cells[y / 4][x / 2] |= 1 << bit;
}

fn raster_line(cells: &mut [Vec<u8>], cols: usize, from: PlotPoint, to: PlotPoint, dashed: bool) {
    let from = dot_coordinates(from, cols);
    let to = dot_coordinates(to, cols);
    let steps = from.0.abs_diff(to.0).max(from.1.abs_diff(to.1)).max(1);
    for step in 0..=steps {
        if dashed && step != 0 && step != steps && (step / 2) % 2 != 0 {
            continue;
        }
        let amount = step as f64 / steps as f64;
        let x = (from.0 as f64 + (to.0 as f64 - from.0 as f64) * amount).round() as usize;
        let y = (from.1 as f64 + (to.1 as f64 - from.1 as f64) * amount).round() as usize;
        set_dot(cells, x, y);
    }
}

fn braille(bits: u8) -> char {
    char::from_u32(0x2800 + u32::from(bits)).unwrap_or(' ')
}

#[cfg(test)]
pub(super) fn render(chart: &DemandChart, zone: &Zone, width: usize, p: Palette) -> Vec<Text> {
    render_with_model(chart, zone, width, p, None).0
}

pub(super) fn render_with_model(
    chart: &DemandChart,
    zone: &Zone,
    width: usize,
    p: Palette,
    cycle: Option<(i64, i64)>,
) -> (Vec<Text>, Option<PlotModel>) {
    let Some(mut model) = PlotModel::with_cycle(chart, cycle) else {
        return (wrapped("No quota observations", width, p), None);
    };
    if width < 20 || model.ended_at <= model.started_at {
        let mut lines = Vec::new();
        if let Some((at, used)) = model.latest {
            lines.extend(wrapped(
                &format!("Reading {used:.0}% {}", clock(at, zone)),
                width,
                p,
            ));
        }
        lines.extend(wrapped(
            &format!("Now {}", clock(chart.now, zone)),
            width,
            p,
        ));
        return (lines, None);
    }

    let cols = width - 5;
    let ticks = cycle.map(|_| axis(&mut model, zone, cols));
    let mut observed = vec![vec![0; cols]; HEIGHT];
    let mut projected = vec![vec![0; cols]; HEIGHT];
    if let Some((from, to)) = model.projection {
        raster_line(&mut projected, cols, from, to, true);
    }
    for point in &model.singles {
        let (x, y) = dot_coordinates(*point, cols);
        set_dot(&mut observed, x, y);
    }
    for path in &model.observed {
        for pair in path.windows(2) {
            raster_line(&mut observed, cols, pair[0], pair[1], false);
        }
    }

    let now_x = dot_coordinates(
        PlotPoint {
            x: model.now,
            y: 0.0,
        },
        cols,
    )
    .0 / 2;
    let mut lines = Vec::new();
    for y in 0..HEIGHT {
        let label = format!("{:>3} ", 100 - y * 100 / (HEIGHT - 1));
        let mut result = text(format!("{label}│"), p.muted);
        for x in 0..cols {
            let (ch, style) = if x == now_x {
                ('|', p.muted)
            } else if observed[y][x] != 0 {
                (braille(observed[y][x] | projected[y][x]), p.accent)
            } else if projected[y][x] != 0 {
                (braille(projected[y][x]), p.muted)
            } else {
                ticks
                    .as_ref()
                    .map_or((' ', p.muted), |(marks, _)| (marks[x], p.border))
            };
            result.spans.push(Span::styled(ch.to_string(), style));
        }
        lines.push(result);
    }

    if let Some((_, labels)) = ticks {
        lines.push(text(format!("     {labels}"), p.muted));
    }
    lines.extend(wrapped(
        &model.latest.map_or_else(
            || format!("Now {}", clock(chart.now, zone)),
            |(at, used)| {
                format!(
                    "Reading {used:.0}% {}  Now {}",
                    clock(at, zone),
                    clock(chart.now, zone)
                )
            },
        ),
        width,
        p,
    ));
    if let Some((_, end)) = chart.projection {
        lines.extend(wrapped(&format!("End {}", clock(end.at, zone)), width, p));
    }
    (lines, Some(model))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        config::Ui,
        quota::{ChartPoint, Evidence},
    };

    fn point(at: i64, used: f64) -> ChartPoint {
        ChartPoint { at, used }
    }

    fn sample_chart() -> DemandChart {
        DemandChart {
            segments: vec![vec![point(600, 25.0), point(1200, 50.0)]],
            projection: Some((point(1200, 50.0), point(2400, 100.0))),
            now: 1380,
            evidence: Evidence::Ready,
        }
    }

    fn plain(lines: &[Text]) -> String {
        lines
            .iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>()
            .join("\n")
    }

    fn is_braille(ch: char) -> bool {
        ('\u{2801}'..='\u{28ff}').contains(&ch)
    }

    fn braille_bits(lines: &[Text], dot_x: usize, dot_y: usize) -> u8 {
        let ch = lines[dot_y / 4].spans[1 + dot_x / 2]
            .content
            .chars()
            .next()
            .unwrap();
        u8::try_from((ch as u32).saturating_sub(0x2800)).unwrap_or(0)
    }

    fn rendered_dot(lines: &[Text], dot_x: usize, dot_y: usize) -> bool {
        let bit = match (dot_x % 2, dot_y % 4) {
            (0, 0) => 0,
            (0, 1) => 1,
            (0, 2) => 2,
            (0, 3) => 6,
            (1, 0) => 3,
            (1, 1) => 4,
            (1, 2) => 5,
            (1, 3) => 7,
            _ => unreachable!(),
        };
        braille_bits(lines, dot_x, dot_y) & (1 << bit) != 0
    }

    fn column_has_dot(lines: &[Text], dot_x: usize) -> bool {
        (0..HEIGHT * 4).any(|dot_y| rendered_dot(lines, dot_x, dot_y))
    }

    #[test]
    fn compact_axis_uses_local_ticks_and_fixed_cycle_bounds() {
        let p = Palette::new(&Ui::default());
        let zone = "Asia/Kathmandu".parse().unwrap();
        let (lines, model) = render_with_model(&sample_chart(), &zone, 80, p, Some((0, 604800)));
        let model = model.unwrap();
        assert_eq!(model.grid.len(), 14);
        assert_eq!(model.grid[0], (23400.0 / 604800.0, false)); // UTC+05:30 in 1970
        assert_eq!(model.now, 1380.0 / 604800.0);
        let labels = lines[HEIGHT].to_string();
        assert_eq!(labels.split_whitespace().count(), 7);
        assert!(!labels.contains(':'));
        assert!(lines[0].to_string().contains('┆'));
        assert!(lines[HEIGHT + 1].to_string().starts_with("Reading"));
        let utc = "UTC".parse().unwrap();
        let (lines, model) = render_with_model(&sample_chart(), &utc, 80, p, Some((-600, 17400)));
        assert_eq!(model.unwrap().grid.len(), 5);
        assert_eq!(
            lines[HEIGHT]
                .to_string()
                .split_whitespace()
                .collect::<Vec<_>>(),
            ["00:00", "01:00", "02:00", "03:00", "04:00"]
        );
        let start = "2026-03-08T05:00:00Z"
            .parse::<Timestamp>()
            .unwrap()
            .as_second();
        let zone = "America/New_York".parse().unwrap();
        let mut m = PlotModel::with_cycle(&sample_chart(), Some((start, start + 18000))).unwrap();
        let (_, label) = axis(&mut m, &zone, 75);
        assert!(label.contains("01:00") && label.contains("03:00") && !label.contains("02:00"));
    }

    #[test]
    fn model_keeps_unrounded_coordinates_paths_singles_projection_and_now() {
        for name in ["5h", "7d"] {
            let chart = DemandChart {
                segments: vec![
                    vec![point(10, 0.0), point(20, 25.0)],
                    vec![point(25, 50.0), point(30, 60.0)],
                    vec![point(35, 75.0)],
                ],
                projection: Some((point(30, 60.0), point(40, 100.0))),
                now: 25,
                evidence: Evidence::Ready,
            };
            let model = PlotModel::from_chart(&chart).unwrap();
            assert_eq!((model.started_at, model.ended_at), (10, 40), "{name}");
            assert_eq!(model.observed.len(), 2, "{name}");
            assert_eq!(
                model.singles,
                vec![PlotPoint {
                    x: 5.0 / 6.0,
                    y: 0.75
                }]
            );
            assert_eq!(model.observed[0][0], PlotPoint { x: 0.0, y: 0.0 });
            assert_eq!(
                model.observed[0][1],
                PlotPoint {
                    x: 1.0 / 3.0,
                    y: 0.25
                }
            );
            assert_eq!(
                model.projection.unwrap().1,
                PlotPoint { x: 1.0, y: 1.0 },
                "{name}"
            );
            assert_eq!(model.now, 0.5, "{name}");
        }
    }

    #[test]
    fn rendered_periods_keep_endpoints_midpoints_segment_gaps_and_singles() {
        let zone = "UTC".parse().unwrap();
        let palette = Palette::new(&Ui::default());
        for (name, unit) in [("5h", 300_i64), ("7d", 10_080_i64)] {
            let chart = DemandChart {
                segments: vec![
                    vec![point(0, 50.0), point(2 * unit, 50.0)],
                    vec![point(4 * unit, 25.0), point(5 * unit, 25.0)],
                    vec![point(6 * unit, 75.0)],
                ],
                projection: None,
                now: 8 * unit,
                evidence: Evidence::Ready,
            };
            let lines = render(&chart, &zone, 25, palette);
            let output = plain(&lines);
            for (x, y) in [(0, 10), (5, 10), (10, 10), (20, 14), (24, 14), (29, 5)] {
                assert!(rendered_dot(&lines, x, y), "{name} ({x}, {y}): {output}");
            }
            assert!(
                (11..20).all(|x| !column_has_dot(&lines, x)),
                "{name} reset/missing gap: {output}"
            );
            assert!(
                (25..29).all(|x| !column_has_dot(&lines, x)),
                "{name} single-point gap: {output}"
            );
        }
    }

    #[test]
    fn no_observations_and_zero_time_range_use_safe_alternatives() {
        let zone = "UTC".parse().unwrap();
        let palette = Palette::new(&Ui::default());
        let missing = DemandChart {
            segments: Vec::new(),
            projection: None,
            now: 10,
            evidence: Evidence::Missing,
        };
        assert_eq!(
            plain(&render(&missing, &zone, 20, palette)),
            "No quota\nobservations"
        );
        assert!(!render(&missing, &zone, 0, palette).is_empty());

        let same_time = DemandChart {
            segments: vec![vec![point(10, 50.0)]],
            projection: None,
            now: 10,
            evidence: Evidence::Ready,
        };
        let output = plain(&render(&same_time, &zone, 42, palette));
        assert!(
            output.contains("Reading 50%") && output.contains("Now"),
            "{output}"
        );
    }

    #[test]
    fn latest_reading_uses_last_value_at_maximum_time_for_every_width() {
        let zone = "UTC".parse().unwrap();
        let palette = Palette::new(&Ui::default());
        let chart = DemandChart {
            segments: vec![
                vec![point(10, 10.0), point(20, 20.0)],
                vec![point(20, 80.0)],
                vec![point(15, 30.0)],
            ],
            projection: None,
            now: 30,
            evidence: Evidence::Ready,
        };
        assert_eq!(
            PlotModel::from_chart(&chart).unwrap().latest,
            Some((20, 80.0))
        );
        for width in [19, 20, 42] {
            let lines = render(&chart, &zone, width, palette);
            let output = plain(&lines);
            assert!(output.contains("Reading 80%"), "width {width}: {output}");
            assert!(!output.contains("Reading 20%"), "width {width}: {output}");
            if width >= 20 {
                assert!(output.chars().any(is_braille), "width {width}: {output}");
            }
        }

        let zero_span = DemandChart {
            segments: vec![vec![point(20, 20.0)], vec![point(20, 80.0)]],
            projection: None,
            now: 20,
            evidence: Evidence::Ready,
        };
        let output = plain(&render(&zero_span, &zone, 42, palette));
        assert!(output.contains("Reading 80%"), "{output}");
        assert!(!output.contains("Reading 20%"), "{output}");
    }

    #[test]
    fn output_uses_all_braille_dots_without_a_projection() {
        let mut segments = Vec::new();
        for used in [100.0, 95.0, 89.0, 84.0] {
            for at in [0, 1] {
                segments.push(vec![point(at, used)]);
            }
        }
        let chart = DemandChart {
            segments,
            projection: None,
            now: 28,
            evidence: Evidence::Ready,
        };
        let zone = "UTC".parse().unwrap();
        let palette = Palette::new(&Ui::default());
        let lines = render(&chart, &zone, 20, palette);
        assert_eq!(lines[0].spans[1].content.as_ref(), "\u{28ff}");
        assert_eq!(lines[0].spans[1].style, palette.accent);
        assert!(
            lines[..HEIGHT]
                .iter()
                .flat_map(|line| line.spans.iter().skip(1))
                .filter(|span| span.content.chars().next().is_some_and(is_braille))
                .all(|span| span.style == palette.accent)
        );
    }

    #[test]
    fn output_unions_nonintersecting_masks_and_keeps_line_styles() {
        let chart = DemandChart {
            segments: vec![
                vec![point(0, 100.0)],
                vec![point(0, 100.0)],
                vec![point(0, 0.0), point(6, 0.0)],
            ],
            projection: Some((point(1, 100.0), point(28, 100.0))),
            now: 14,
            evidence: Evidence::Ready,
        };
        let zone = "UTC".parse().unwrap();
        let palette = Palette::new(&Ui::default());
        let lines = render(&chart, &zone, 20, palette);

        assert_eq!(lines[0].spans[1].content.as_ref(), "\u{2809}");
        assert_eq!(lines[0].spans[1].style, palette.accent);
        assert_eq!(lines[0].spans[3].content.as_ref(), "\u{2808}");
        assert_eq!(lines[0].spans[3].style, palette.muted);
        assert!(!rendered_dot(&lines, 3, 0) && !rendered_dot(&lines, 4, 0));
        assert!((0..=6).all(|x| rendered_dot(&lines, x, 19)));
    }

    #[test]
    fn braille_paths_remain_separate_and_now_wins_every_intersection() {
        let chart = DemandChart {
            segments: vec![
                vec![point(0, 0.0), point(100, 100.0)],
                vec![point(0, 100.0), point(100, 0.0)],
                vec![point(50, 50.0)],
            ],
            projection: Some((point(100, 50.0), point(200, 100.0))),
            now: 100,
            evidence: Evidence::Ready,
        };
        let zone = "UTC".parse().unwrap();
        let palette = Palette::new(&Ui::default());
        let lines = render(&chart, &zone, 42, palette);
        let model = PlotModel::from_chart(&chart).unwrap();
        let now_x = dot_coordinates(
            PlotPoint {
                x: model.now,
                y: 0.0,
            },
            37,
        )
        .0 / 2;
        for row in &lines[..HEIGHT] {
            assert_eq!(row.to_string().chars().nth(5 + now_x), Some('|'));
        }
        let output = plain(&lines);
        assert!(output.chars().any(is_braille), "{output}");
        assert!(!output.contains('┊') && output.contains('│'), "{output}");
    }

    #[test]
    fn lines_and_time_labels_fit_each_supported_width() {
        let chart = sample_chart();
        let zone = "UTC".parse().unwrap();
        let palette = Palette::new(&Ui::default());
        for width in [12, 19, 20, 42, 80] {
            let lines = render(&chart, &zone, width, palette);
            assert!(
                lines.iter().all(|line| line.width() <= width),
                "width {width}"
            );
            let output = plain(&lines);
            assert!(output.contains("50%") && output.contains("Now"), "{output}");
            if width >= 20 {
                assert!(
                    output.chars().any(is_braille) && output.contains('|'),
                    "{output}"
                );
            }
        }
        assert!(
            wrapped("利用 quota", 6, palette)
                .iter()
                .all(|line| line.width() <= 6)
        );
    }
}
