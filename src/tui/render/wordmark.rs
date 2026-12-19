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
    let color = p.logo[row.min(p.logo.len() - 1)];
    let pixel = |x, y| {
        if ink(x, y) {
            Some(color)
        } else if x > 0 && y > 0 && ink(x - 1, y - 1) {
            p.shadow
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
