use super::*;

pub(super) fn tabs(page: Page, p: Palette, w: usize) -> Text {
    let options = [
        (Page::Summary, "1", "Overview"),
        (Page::Trend, "2", "Trend"),
        (Page::Models, "3", "Breakdown"),
        (Page::Demand, "5", "Demand"),
        (Page::Settings, "4", "Settings"),
        (Page::Diagnostics, "d", "Diagnostics"),
        (Page::Activity, "6", "Activity"),
        (Page::Help, "?", "Help"),
    ];
    let Some(active) = options.iter().position(|(item, _, _)| *item == page) else {
        return Line::default();
    };
    let full = options[..5]
        .iter()
        .map(|(_, key, label)| key.len() + label.len() + 3)
        .sum::<usize>();
    let mut parts = Vec::new();
    if full <= w && active < 5 {
        for (item, key, label) in options {
            let selected = item == page;
            let size = key.len() + label.len() + 3;
            if !selected && parts.iter().map(|s: &Span| s.width()).sum::<usize>() + size > w {
                continue;
            }
            parts.push(Span::styled(
                if selected {
                    format!("[{key} {label}]")
                } else {
                    format!(" {key} {label} ")
                },
                if selected { p.selected } else { p.secondary },
            ));
        }
    } else {
        let (_, key, label) = options[active];
        let selected = format!("[{key} {label}]");
        let selected = if selected.len() <= w {
            selected
        } else {
            clip(label, w)
        };
        let mut room = w.saturating_sub(selected.len());
        parts.push(Span::styled(selected, p.selected));
        for (i, (_, key, label)) in options.iter().enumerate().take(5) {
            if i == active {
                continue;
            }
            let item = format!(" {key} {label}");
            if item.len() <= room {
                room -= item.len();
                parts.push(Span::styled(item, p.secondary));
            } else if room >= 2 {
                parts.push(Span::styled(format!(" {key}"), p.key));
                room -= 2;
            }
        }
    }
    Line::from(parts)
}

pub(super) fn ranges(a: &App, p: Palette, w: usize) -> Vec<Text> {
    let (labels, selected): (Vec<&str>, Option<usize>) = if a.page == Page::Models {
        use crate::aggregate::Period;
        (
            vec!["Today", "Week", "Month"],
            Some(match a.selection.period {
                Period::Today => 0,
                Period::Week => 1,
                Period::Month => 2,
            }),
        )
    } else {
        let selected = match a.selection.range {
            crate::dashboard::Range::Preset(i) => Some(i),
            crate::dashboard::Range::Dates(..) => None,
        };
        (
            vec![
                "24h", "7d", "30d", "12w", "12m", "Today", "Week", "Month", "Custom",
            ],
            selected,
        )
    };
    let selected = selected.unwrap_or(labels.len() - 1);
    let mut lines = Vec::new();
    let mut line = Line::default();
    let mut labels: Vec<_> = labels.into_iter().enumerate().collect();
    if w < 24 {
        labels.rotate_left(selected);
    }
    for (i, label) in labels {
        let item = if i == selected {
            format!("[{label}]")
        } else {
            label.to_owned()
        };
        if line.width() > 0 && line.width() + item.len() + 1 > w {
            lines.push(std::mem::take(&mut line));
        }
        if line.width() > 0 {
            line.push_span(" ");
        }
        line.push_span(Span::styled(
            item,
            if i == selected { p.selected } else { p.muted },
        ));
    }
    if line.width() > 0 {
        lines.push(line);
    }
    if let crate::dashboard::Range::Dates(start, end) = a.selection.range
        && a.page != Page::Models
    {
        lines.push(text(format!("{start} to {end}"), p.secondary));
    }
    lines
}
