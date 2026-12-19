use super::{Palette, Span, Text};

const FACE: [&str; 8] = [
    "#######   #####   ##   ##  #######   #####    #####   ##   ##",
    "#######  #######  ##  ###  #######  #######  #######  ##  ###",
    "  ###    ##   ##  ## ###     ###    ##   ##  ##   ##  ## ### ",
    "  ###    ##   ##  #####      ###    ##   ##  ##       #####  ",
    "  ###    ##   ##  #####      ###    ##   ##  ##       #####  ",
    "  ###    ##   ##  ## ###     ###    ##   ##  ##   ##  ## ### ",
    "  ###    #######  ##  ###    ###    #######  #######  ##  ###",
    "  ###     #####   ##   ##    ###     #####    #####   ##   ##",
];
const INITIALS: [&str; 5] = [
    "####  ####",
    "####  ####",
    " ##    ## ",
    " ##    ## ",
    " ##    ## ",
];

pub(super) const MINI_WIDTH: usize = INITIALS[0].len() + 2;
pub(super) const WIDTH: usize = FACE[0].len() + 1;
pub(super) const HEIGHT: usize = 5;

fn pixels(mask: &[&str], row: usize, p: Palette) -> Text {
    let ink = |x, y: usize| {
        mask.get(y)
            .is_some_and(|r| r.as_bytes().get(x) == Some(&b'#'))
    };
    let last = (mask[0].len() - 1) as f32;
    let shadow = p.logo_shadow();
    let pixel = |x, y| {
        if ink(x, y) {
            Some(p.logo_at(row, x as f32 / last))
        } else if x > 0 && y > 0 && ink(x - 1, y - 1) {
            shadow
        } else {
            None
        }
    };
    (0..=mask[0].len())
        .map(|x| match (pixel(x, row * 2), pixel(x, row * 2 + 1)) {
            (Some(top), Some(bottom)) if top == bottom => {
                let mut fill = top;
                fill.bg = top.fg;
                Span::styled("█", fill)
            }
            (Some(mut top), Some(bottom)) => {
                top.bg = bottom.fg;
                Span::styled("▀", top)
            }
            (Some(top), None) => Span::styled("▀", top),
            (None, Some(bottom)) => Span::styled("▄", bottom),
            (None, None) => Span::raw(" "),
        })
        .collect()
}

pub(super) fn mini(p: Palette) -> [Text; 3] {
    std::array::from_fn(|row| {
        let mut line = if p.ascii {
            Text::styled(INITIALS[row * 2], p.logo[row])
        } else {
            pixels(&INITIALS, row, p)
        };
        line.push_span(Span::raw(" ".repeat(MINI_WIDTH - line.width())));
        line
    })
}

pub(super) fn full(p: Palette) -> [Text; HEIGHT] {
    std::array::from_fn(|row| {
        let line = if p.ascii {
            Text::styled(FACE[[0, 2, 3, 5, 7][row]], p.logo[row.min(3)])
        } else {
            pixels(&FACE, row, p)
        };
        line.centered()
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Ui;
    use ratatui::{
        buffer::Buffer,
        layout::Rect,
        widgets::{Paragraph, Widget},
    };
    use std::time::Duration;

    fn draw<const N: usize>(lines: [Text; N], width: usize) -> Buffer {
        let area = Rect::new(0, 0, width as u16, N as u16);
        let mut buffer = Buffer::empty(area);
        Paragraph::new(Vec::from(lines)).render(area, &mut buffer);
        buffer
    }

    fn frames(mut p: Palette, millis: u64) -> [Buffer; 2] {
        p.animate(Duration::from_millis(millis));
        [draw(mini(p), MINI_WIDTH), draw(full(p), WIDTH)]
    }

    fn check_frame(before: &Buffer, after: &Buffer) {
        assert_eq!(before.area, after.area);
        assert_ne!(before[(0, 0)].fg, after[(0, 0)].fg);
        assert!((1..after.area.width).any(|x| {
            let cell = &after[(x, 0)];
            cell.symbol() == "█" && cell.fg != after[(0, 0)].fg
        }));
        for (a, b) in before.content().iter().zip(after.content()) {
            assert_eq!(a.symbol(), b.symbol());
            assert_eq!(a.modifier, b.modifier);
            if a.symbol() == " " {
                assert_eq!(a, b);
            }
        }
    }

    #[test]
    fn both_wordmarks_flow_without_moving_a_single_cell() {
        let restricted = std::env::var_os("NO_COLOR").is_some()
            || std::env::var("TERM").is_ok_and(|s| s == "dumb");
        for theme in ["dark", "light"] {
            for color in ["truecolor", "256"] {
                let p = Palette::new(&Ui {
                    theme: theme.into(),
                    color: color.into(),
                    ..Ui::default()
                });
                assert_eq!(p.can_animate(), !restricted);
                let start = frames(p, 0);
                assert_eq!(start, frames(p, 8000));
                for time in [1200, 2600, 4000, 6300] {
                    let next = frames(p, time);
                    if restricted {
                        assert_eq!(start, next);
                    } else {
                        for (before, after) in start.iter().zip(next.iter()) {
                            check_frame(before, after);
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn fallback_wordmarks_are_static() {
        for (theme, color, border) in [
            ("mono", "truecolor", "plain"),
            ("dark", "mono", "plain"),
            ("light", "16", "rounded"),
            ("dark", "truecolor", "ascii"),
            ("light", "256", "ascii"),
        ] {
            let p = Palette::new(&Ui {
                theme: theme.into(),
                color: color.into(),
                border: border.into(),
                ..Ui::default()
            });
            assert!(!p.can_animate());
            assert_eq!(frames(p, 0), frames(p, 3300));
        }
    }
}
