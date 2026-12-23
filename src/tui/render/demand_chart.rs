use super::{Palette, Span, Text, text};
use crate::{clock::Zone, quota::DemandChart};
use jiff::Timestamp;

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
        if !row.is_empty() && row.len() + 1 + word.len() > width {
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

pub(super) fn render(chart: &DemandChart, zone: &Zone, width: usize, p: Palette) -> Vec<Text> {
    let Some(first) = chart.segments.iter().flatten().map(|v| v.at).min() else {
        return wrapped("No quota observations", width, p);
    };
    let last = chart
        .projection
        .map_or(chart.now, |(_, end)| end.at.max(chart.now));
    if width < 20 || last <= first {
        let mut lines = Vec::new();
        if let Some(point) = chart.segments.iter().flatten().max_by_key(|v| v.at) {
            lines.extend(wrapped(
                &format!("Reading {:.0}% {}", point.used, clock(point.at, zone)),
                width,
                p,
            ));
        }
        lines.extend(wrapped(
            &format!("Now {}", clock(chart.now, zone)),
            width,
            p,
        ));
        return lines;
    }
    const HEIGHT: usize = 5;
    let cols = width - 5;
    let span = last.saturating_sub(first) as f64;
    let xy = |at: i64, used: f64| {
        let x = ((at.saturating_sub(first) as f64 / span) * (cols - 1) as f64)
            .round()
            .clamp(0.0, (cols - 1) as f64) as usize;
        let y = ((100.0 - used.clamp(0.0, 100.0)) * (HEIGHT - 1) as f64 / 100.0).round() as usize;
        (x, y)
    };
    let mut cells = vec![vec![' '; cols]; HEIGHT];
    let (now_x, _) = xy(chart.now, 0.0);
    for row in &mut cells {
        row[now_x] = '|';
    }
    let mut line = |a: (usize, usize), b: (usize, usize), mark: char, dotted: bool| {
        let steps = a.0.abs_diff(b.0).max(a.1.abs_diff(b.1)).max(1);
        for i in 0..=steps {
            if dotted && i % 2 != 0 {
                continue;
            }
            let t = i as f64 / steps as f64;
            let x = (a.0 as f64 + (b.0 as f64 - a.0 as f64) * t).round() as usize;
            let y = (a.1 as f64 + (b.1 as f64 - a.1 as f64) * t).round() as usize;
            cells[y][x] = mark;
        }
    };
    if let Some((a, b)) = chart.projection {
        line(xy(a.at, a.used), xy(b.at, b.used), '.', true);
    }
    for segment in &chart.segments {
        if let Some(first) = segment.first() {
            let pos = xy(first.at, first.used);
            line(pos, pos, '#', false);
        }
        for pair in segment.windows(2) {
            line(
                xy(pair[0].at, pair[0].used),
                xy(pair[1].at, pair[1].used),
                '#',
                false,
            );
        }
    }
    let mut lines = Vec::new();
    for (y, row) in cells.into_iter().enumerate() {
        let label = format!("{:>3} ", 100 - y * 100 / (HEIGHT - 1));
        let mut result = text(format!("{label}|"), p.muted);
        for ch in row {
            result.spans.push(Span::styled(
                ch.to_string(),
                if ch == '#' { p.accent } else { p.muted },
            ));
        }
        lines.push(result);
    }
    let observed = chart.segments.iter().flatten().max_by_key(|v| v.at);
    lines.extend(wrapped(
        &observed.map_or_else(
            || format!("Now {}", clock(chart.now, zone)),
            |point| {
                format!(
                    "Reading {:.0}% {}  Now {}",
                    point.used,
                    clock(point.at, zone),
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
    lines
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        config::Ui,
        quota::{ChartPoint, Evidence},
    };

    #[test]
    fn lines_and_time_labels_fit_each_supported_width() {
        let point = |at, used| ChartPoint { at, used };
        let chart = DemandChart {
            segments: vec![vec![point(600, 25.0), point(1200, 50.0)]],
            projection: Some((point(1200, 50.0), point(2400, 100.0))),
            now: 1380,
            evidence: Evidence::Ready,
        };
        let zone = "UTC".parse().unwrap();
        let palette = Palette::new(&Ui::default());
        for width in [12, 19, 20, 42, 80] {
            let lines = render(&chart, &zone, width, palette);
            assert!(
                lines.iter().all(|line| line.width() <= width),
                "width {width}"
            );
            let plain = lines
                .iter()
                .map(ToString::to_string)
                .collect::<Vec<_>>()
                .join("\n");
            assert!(plain.contains("50%") && plain.contains("Now"), "{plain}");
            if width >= 20 {
                assert!(
                    plain.contains('#') && plain.contains('.') && plain.contains('|'),
                    "{plain}"
                );
            }
        }
    }
}
