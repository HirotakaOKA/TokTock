use super::{Palette, Span, Text};
use crate::{config::LogoAnimation, tui::palette::tint};
use ratatui::{buffer::Buffer, layout::Rect, style::Style};
use std::time::Duration;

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

/// Paint the moving first T while the remaining letters fade away.
/// Source and destination are the full mark and the small T cell bounds.
pub(in crate::tui) fn intro(
    target: &mut Buffer,
    source: Rect,
    destination: Rect,
    p: Palette,
    progress: f32,
) {
    if !p.can_animate() {
        for (row, line) in ["####", " ## "].iter().enumerate() {
            for (col, ch) in line.chars().enumerate() {
                let pos = (destination.x + col as u16, destination.y + row as u16);
                if ch != '#' || !target.area.contains(pos.into()) {
                    continue;
                }
                let cell = &mut target[pos];
                if cell.symbol().trim().is_empty() {
                    cell.set_char(ch).set_style(p.logo[0]);
                }
            }
        }
        return;
    }
    let t = progress.clamp(0.0, 1.0);
    let t = t * t * (3.0 - 2.0 * t);
    let lerp = |a: f32, b: f32| a + (b - a) * t;
    let x0 = lerp(source.x as f32, destination.x as f32);
    let y0 = lerp(source.y as f32 * 2.0, destination.y as f32 * 2.0);
    let sx = lerp(
        source.width as f32 / WIDTH as f32,
        destination.width as f32 / 7.0,
    );
    let sy = lerp(
        source.height as f32 * 2.0 / 10.0,
        destination.height as f32 * 2.0 / 8.0,
    );
    let columns_visible = if t == 1.0 { 7 } else { FACE[0].len() };
    let left = x0.floor() as u16;
    let top = (y0 / 2.0).floor() as u16;
    let right = (x0 + columns_visible as f32 * sx).ceil() as u16;
    let bottom = ((y0 + 8.0 * sy) / 2.0).ceil() as u16;
    let bounds = Rect::new(
        left,
        top,
        right.saturating_sub(left),
        bottom.saturating_sub(top),
    )
    .intersection(target.area);
    let mut coverage = vec![0.0_f32; bounds.width as usize * bounds.height as usize * 2];
    let mut columns = vec![0.0_f32; bounds.width as usize * bounds.height as usize * 2];
    for (y, row) in FACE.iter().enumerate() {
        for (x, &pixel) in row.as_bytes().iter().enumerate() {
            if pixel != b'#' || x >= columns_visible {
                continue;
            }
            let opacity = if x < 7 { 1.0 } else { 1.0 - t };
            let left = x0 + x as f32 * sx;
            let top = y0 + y as f32 * sy;
            let right = left + sx;
            let bottom = top + sy;
            for dy in (top.floor() as i32).max(bounds.y as i32 * 2)
                ..(bottom.ceil() as i32).min(bounds.bottom() as i32 * 2)
            {
                for dx in (left.floor() as i32).max(bounds.x as i32)
                    ..(right.ceil() as i32).min(bounds.right() as i32)
                {
                    let area = (right.min(dx as f32 + 1.0) - left.max(dx as f32))
                        * (bottom.min(dy as f32 + 1.0) - top.max(dy as f32))
                        * opacity;
                    let i = (dy - bounds.y as i32 * 2) as usize * bounds.width as usize
                        + (dx - bounds.x as i32) as usize;
                    coverage[i] += area;
                    columns[i] += area * x as f32 / (FACE[0].len() - 1) as f32;
                }
            }
        }
    }
    for y in 0..bounds.height as usize {
        for x in 0..bounds.width as usize {
            let i = y * 2 * bounds.width as usize + x;
            let j = i + bounds.width as usize;
            let dot = |k: usize| {
                let a = coverage[k].min(1.0);
                let u = if a > 0.0 {
                    columns[k] / coverage[k]
                } else {
                    0.0
                };
                tint(p.base, None, p.logo_at(y.min(3), u), a)
            };
            let (symbol, style) = block(dot(i), dot(j));
            if symbol != " "
                && target[(bounds.x + x as u16, bounds.y + y as u16)]
                    .symbol()
                    .trim()
                    .is_empty()
            {
                let cell = &mut target[(bounds.x + x as u16, bounds.y + y as u16)];
                cell.reset();
                cell.set_style(p.base).set_symbol(symbol).set_style(style);
            }
        }
    }
}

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
        .map(|x| {
            let (symbol, style) = block(pixel(x, row * 2), pixel(x, row * 2 + 1));
            Span::styled(symbol, style)
        })
        .collect()
}

// The static and moving paths share both the source masks and half-block encoding.
fn block(top: Option<Style>, bottom: Option<Style>) -> (&'static str, Style) {
    match (top, bottom) {
        (Some(mut top), Some(bottom)) => {
            let symbol = if top == bottom { "█" } else { "▀" };
            top.bg = bottom.fg;
            (symbol, top)
        }
        (Some(top), None) => ("▀", top),
        (None, Some(bottom)) => ("▄", bottom),
        (None, None) => (" ", Style::default()),
    }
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

/// A letter owns its original width and one guard column on either side.
/// Neighbouring guards never share a cell, even at opposite depth extremes.
#[derive(Clone, Copy)]
pub(in crate::tui) struct Mark {
    pub area: Rect,
    mask: &'static [&'static str],
    stride: usize,
    palette: Palette,
    delay: Duration,
    duration: Duration,
    length: Duration,
    amplitude: f32,
    vertical: f32,
    shadow: bool,
}

impl Mark {
    pub fn new(
        area: Rect,
        compact: bool,
        palette: Palette,
        settings: LogoAnimation,
    ) -> Option<Self> {
        let (mask, count, rows, pulse) = if compact {
            (INITIALS.as_slice(), 2, 3, settings.compact)
        } else {
            (FACE.as_slice(), 7, HEIGHT, settings.expanded)
        };
        let amplitude = pulse.scale_amplitude;
        let required = if compact { MINI_WIDTH } else { WIDTH + 4 };
        if !palette.can_animate()
            || amplitude == 0.0
            || area.height < rows as u16
            || area.width < required as u16
        {
            return None;
        }
        let stride = (mask[0].len() + 2) / count;
        let width = (stride * count) as u16;
        // Compact already reserves a pad on the left inside the frame. Overview
        // centers the existing 62 columns, including the right-hand shadow.
        let origin = if compact {
            area.x
        } else {
            area.x + area.width.checked_sub(width - 1)? / 2
        };
        let area = Rect::new(origin.checked_sub(1)?, area.y, width, rows as u16);
        Some(Self {
            area,
            mask,
            stride,
            palette,
            delay: Duration::from_millis(pulse.character_delay_ms.into()),
            duration: Duration::from_millis(pulse.character_duration_ms.into()),
            length: Duration::from_millis(pulse.length_ms(count as u32).into()),
            amplitude,
            vertical: pulse.vertical_amplitude * 2.0,
            shadow: pulse.shadow_enabled,
        })
    }

    fn count(self) -> usize {
        self.area.width as usize / self.stride
    }

    pub fn length(self) -> Duration {
        self.length
    }

    fn depth(self, t: Duration, letter: usize) -> f32 {
        let local = t.saturating_sub(self.delay * letter as u32);
        if local.is_zero() || local >= self.duration {
            return 0.0;
        }
        // The peak of sin(2x) sin²(x) is 3√3/8. Normalize so the configured
        // amplitude is the actual peak and a four-dot T still visibly changes.
        let x = std::f32::consts::PI * local.div_duration_f32(self.duration);
        (2.0 * x).sin() * x.sin().powi(2) * (8.0 / (3.0 * 3.0_f32.sqrt()))
    }

    pub fn paint(self, target: &mut Buffer, t: Duration, strength: f32) {
        for i in 0..self.count() {
            let z = self.depth(t, i) * strength;
            if z.abs() < 0.0001 {
                continue;
            }
            let glyph = Glyph {
                mark: self,
                start: i * self.stride,
            };
            glyph.paint(target, z);
        }
    }
}

struct Glyph {
    mark: Mark,
    start: usize,
}

// The largest slot is 9 columns by 10 half rows. Deposit the transformed
// source rectangles into it. A nearest-dot lookup would round away both pulses.
type Coverage = [[f32; 9]; 10];

impl Glyph {
    fn raster(&self, scale: f32, offset: [f32; 2]) -> Coverage {
        let mut layer = [[0.0; 9]; 10];
        let m = self.mark;
        let width = m.stride - 2;
        let height = m.mask.len();
        let ox = 1.0 + offset[0] + width as f32 * 0.5 * (1.0 - scale);
        let oy = offset[1] + height as f32 * 0.5 * (1.0 - scale);
        for (y, row) in m.mask.iter().enumerate() {
            let top = oy + y as f32 * scale;
            for x in 0..width {
                if row.as_bytes()[self.start + x] != b'#' {
                    continue;
                }
                let left = ox + x as f32 * scale;
                let bottom = top + scale;
                let right = left + scale;
                let y_end = (bottom.ceil() as usize).min(m.area.height as usize * 2);
                let x_end = (right.ceil() as usize).min(m.stride);
                for (dy, row) in layer[..y_end].iter_mut().enumerate().skip(top as usize) {
                    let h = bottom.min(dy as f32 + 1.0) - top.max(dy as f32);
                    for (dx, dot) in row[..x_end].iter_mut().enumerate().skip(left as usize) {
                        let w = right.min(dx as f32 + 1.0) - left.max(dx as f32);
                        *dot += w * h;
                    }
                }
            }
        }
        layer
    }

    fn paint(&self, target: &mut Buffer, z: f32) {
        let m = self.mark;
        let p = m.palette.at_depth(z);
        let delta = m.amplitude * z;
        let height = m.mask.len() as f32;
        // Keep the first and last dot centers inside the vertical envelope.
        let shift = (m.vertical * z).clamp(
            (height - 1.0) * delta * 0.5 - 0.49,
            m.area.height as f32 * 2.0 - height + 0.49 - (height - 1.0) * delta * 0.5,
        );
        let face = self.raster(1.0 + delta, [0.0, shift]);
        // The shadow grows more slowly, with its far edge anchored to the slot.
        let ds = if m.shadow { delta * 0.7 } else { 0.0 };
        let offset = |n: usize| 1.0 - ds * n as f32 * 0.5;
        let shadow = self.raster(1.0 + ds, [offset(m.stride - 2), offset(m.mask.len())]);
        let shade = if m.shadow { p } else { m.palette }.logo_shadow();
        let last = m.mask[0].len() - 1;
        for row in 0..m.area.height as usize {
            for col in 0..m.stride {
                let x = self.start + col;
                let u = x.saturating_sub(1).min(last) as f32 / last as f32;
                let ink = p.logo_at(row, u);
                let dot = |y: usize| {
                    let under = shade.and_then(|s| tint(p.base, None, s, shadow[y][col]));
                    // Accentuate partial outer dots in the direction of travel.
                    // Endpoints retain their exact 0 and 1 coverage.
                    let a = face[y][col];
                    tint(p.base, under, ink, a + z * 0.75 * a * (1.0 - a))
                };
                let (symbol, style) = block(dot(row * 2), dot(row * 2 + 1));
                let cell = &mut target[(m.area.x + x as u16, m.area.y + row as u16)];
                cell.reset();
                cell.set_style(p.base).set_symbol(symbol).set_style(style);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Ui;
    use ratatui::widgets::{Paragraph, Widget};

    fn shape(compact: bool, p: Palette) -> Mark {
        Mark::new(Rect::new(2, 1, 80, 5), compact, p, LogoAnimation::default()).unwrap()
    }

    #[test]
    fn identity_raster_matches_original_cells_and_shadow() {
        for theme in ["dark", "light"] {
            for color in ["truecolor", "256"] {
                let p = Palette::new(&Ui {
                    theme: theme.into(),
                    color: color.into(),
                    ..Ui::default()
                });
                if !p.can_animate() {
                    continue;
                }
                for compact in [true, false] {
                    let m = shape(compact, p);
                    let rect = Rect::new(0, 0, 84, 8);
                    let mut expected = Buffer::empty(rect);
                    expected.set_style(rect, p.base);
                    let mut actual = expected.clone();
                    let lines = if compact {
                        mini(p).to_vec()
                    } else {
                        full(p).to_vec()
                    };
                    Paragraph::new(lines).render(Rect::new(2, 1, 80, 5), &mut expected);
                    for i in 0..m.count() {
                        Glyph {
                            mark: m,
                            start: i * m.stride,
                        }
                        .paint(&mut actual, 0.0);
                    }
                    assert_eq!(actual, expected, "{theme} {color} compact={compact}");
                    for t in [Duration::ZERO, m.length(), Duration::from_secs(3600)] {
                        m.paint(&mut actual, t, 1.0);
                        assert_eq!(actual, expected);
                    }
                }
            }
        }
    }

    #[test]
    fn all_glyphs_grow_and_recede_about_their_own_center() {
        let p = Palette::new(&Ui {
            color: "truecolor".into(),
            ..Ui::default()
        });
        if !p.can_animate() {
            return;
        }
        for compact in [true, false] {
            let m = shape(compact, p);
            assert_eq!(m.count(), if compact { 2 } else { 7 });
            assert_eq!(m.length().as_millis(), if compact { 790 } else { 1290 });
            for i in 0..m.count() {
                let offset = m.delay * i as u32;
                let peak = offset + m.duration / 3;
                assert_eq!(m.depth(offset, i), 0.0);
                assert_eq!(m.depth(offset + m.duration, i), 0.0);
                assert!((1.0 - m.depth(peak, i)).abs() < 1e-5);
                assert!((1.0 + m.depth(peak + m.duration / 3, i)).abs() < 1e-5);
                for j in 0..m.count() {
                    if j != i {
                        assert!(m.depth(peak, j) < 0.95);
                    }
                }
                let glyph = Glyph {
                    mark: m,
                    start: i * m.stride,
                };
                let mass = |scale| {
                    let pixels = glyph.raster(scale, [0., 0.]);
                    for row in &pixels {
                        for v in &row[..m.stride] {
                            assert!((0.0..=1.00001).contains(v));
                        }
                        if m.mask[0].as_bytes()[glyph.start..glyph.start + m.stride - 2]
                            .iter()
                            .all(|&c| c == b'#')
                        {
                            for x in 0..m.stride / 2 {
                                assert!(
                                    (row[x] - row[m.stride - x - 1]).abs() < 1e-5,
                                    "T must stay symmetric"
                                );
                            }
                        }
                    }
                    pixels.into_iter().flatten().sum::<f32>()
                };
                let base = mass(1.0);
                assert!(mass(1.0 + m.amplitude) > base * 1.06);
                assert!(mass(1.0 - m.amplitude) < base * 0.90);
            }
        }
    }

    #[test]
    fn limited_terminals_never_request_a_motion_surface() {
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
            for compact in [true, false] {
                assert!(
                    Mark::new(Rect::new(2, 1, 80, 5), compact, p, LogoAnimation::default())
                        .is_none()
                );
            }
        }
    }
}
