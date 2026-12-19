use super::{Bucket, Dashboard, Granularity, Line, Modifier, Palette, Span, Style, Text};

pub(super) fn meter(share: f64, width: usize, p: Palette, tone: Style) -> [Span<'static>; 2] {
    let fill = if share <= 0. || width == 0 {
        0
    } else {
        ((share * width as f64).round() as usize).clamp(1, width)
    };
    let (solid, track) = if p.ascii { ("#", ".") } else { ("▆", "▁") };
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
    width: usize,
    height: usize,
    p: Palette,
    selected: Option<usize>,
) -> Vec<Text> {
    let n = width.min(buckets.len());
    if n == 0 {
        return Vec::new();
    }
    let boundary = |i: usize| i * buckets.len() / n;
    let values: Vec<i64> = (0..n)
        .map(|i| {
            buckets[boundary(i)..boundary(i + 1)]
                .iter()
                .map(|b| b.total)
                .sum()
        })
        .collect();
    let max = values.iter().copied().max().unwrap_or(0).max(1);
    let levels = if p.ascii {
        [".", ":", "-", "=", "+", "*", "#", "%", "@"]
    } else {
        ["·", "▁", "▂", "▃", "▄", "▅", "▆", "▇", "█"]
    };
    let mut lines = vec![Line::default(); height];
    for (i, v) in values.into_iter().enumerate() {
        let magnitude = (v as f64 / max as f64 * (height * 8) as f64).ceil() as usize;
        let chosen = selected.is_some_and(|k| (boundary(i)..boundary(i + 1)).contains(&k));
        let cols = slot(width, n, i);
        let size = cols.saturating_sub((cols / 4).max(1)).clamp(1, 9);
        let pad = (cols - size) / 2;
        for (y, line) in lines.iter_mut().rev().enumerate() {
            let level = magnitude.saturating_sub(y * 8).min(8);
            let token = if level == 0 && y != 0 {
                " "
            } else {
                levels[level]
            };
            let tone = if chosen {
                if y == 0 {
                    p.accent.add_modifier(Modifier::UNDERLINED)
                } else {
                    p.accent
                }
            } else if level == 0 {
                p.muted
            } else {
                match (y * 8 + level - 1) * 3 / (8 * height) {
                    0 => p.series[1],
                    1 => p.series[0],
                    _ => p.secondary,
                }
            };
            let s = format!(
                "{}{}{}",
                " ".repeat(pad),
                token.repeat(size),
                " ".repeat(cols - size - pad)
            );
            line.push_span(Span::styled(s, tone));
        }
    }
    lines
}

pub(super) fn scale(d: &Dashboard, width: usize, p: Palette) -> Option<Text> {
    let n = d.series.len();
    let (format, required) = match d.grain {
        Granularity::Hour => ("%H:%M", 6),
        Granularity::Month => ("%Y-%m", 8),
        _ => ("%m/%d", 6),
    };
    if n == 0 || width / n < required {
        return None;
    }
    let mut line = Line::default();
    for (i, b) in d.series.iter().enumerate() {
        let tick = d
            .summary
            .timezone
            .local(b.start)
            .strftime(format)
            .to_string();
        let cols = slot(width, n, i);
        line.push_span(Span::styled(format!("{tick:^cols$}"), p.muted));
    }
    Some(line)
}
