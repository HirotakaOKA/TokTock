use super::*;

pub(super) fn tabs(a: &mut App, p: Palette, area: Rect) -> Text {
    let w = usize::from(area.width);
    if !Page::TABS.iter().any(|&(page, _, _)| page == a.page) {
        return Line::default();
    }

    let full = Page::TABS
        .iter()
        .map(|(_, _, name)| name.len() + 4)
        .sum::<usize>();
    let abbreviate = full > w;
    let label = |page, name| {
        if abbreviate && page == Page::Diagnostics {
            "Diag"
        } else {
            name
        }
    };
    let labeled = Page::TABS
        .iter()
        .map(|&(page, _, name)| label(page, name).len() + 4)
        .sum::<usize>();
    let (_, selected_key, selected_name) = Page::TABS
        .iter()
        .find(|&&(page, _, _)| page == a.page)
        .unwrap();
    let selected_width = label(a.page, selected_name).len();
    if labeled > w && w < Page::TABS.len() * 4 + selected_width {
        let active = clip(
            &format!("[{selected_key} {}]", label(a.page, selected_name)),
            w,
        );
        a.tab_hits
            .push((Rect::new(area.x, area.y, active.len() as u16, 1), a.page));
        return Line::styled(active, p.selected);
    }
    // Leave space for every shortcut before adding labels. Positions stay in tab order.
    let mut room = w.saturating_sub(Page::TABS.len() * 4);
    if labeled > w {
        room -= selected_width;
    }
    let mut line = Line::default();
    for (page, key, name) in Page::TABS {
        let selected = page == a.page;
        let name = label(page, name);
        let show = labeled <= w || selected || name.len() <= room;
        if show && !selected && labeled > w {
            room -= name.len();
        }
        let text = match (selected, show) {
            (true, _) => format!("[{key} {name}]"),
            (false, true) => format!(" {key} {name} "),
            (false, false) => format!(" {key}  "),
        };
        let offset = line.width();
        let width = text.len().min(w.saturating_sub(offset));
        if width > 0 {
            a.tab_hits.push((
                Rect::new(area.x + offset as u16, area.y, width as u16, 1),
                page,
            ));
            line.push_span(Span::styled(
                clip(&text, width),
                if selected { p.selected } else { p.secondary },
            ));
        }
    }
    line
}

pub(super) fn ranges(a: &App, p: Palette, w: usize) -> Vec<Text> {
    let mut labels = a.selection.range_labels().to_vec();
    let selected = if let Some(group) = a.selection.range_group() {
        group
    } else {
        labels.push(match a.selection.range {
            crate::dashboard::Range::Preset(_) => "12w",
            crate::dashboard::Range::Dates(..) => "Custom",
        });
        labels.len() - 1
    };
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
