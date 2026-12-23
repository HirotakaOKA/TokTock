#[path = "text.rs"]
mod text;

use super::{CLOSE_CELLS, MENU_CELLS, preferences::Profile, wide};
use anyhow::{Result, ensure};
use ratatui::{
    buffer::Buffer,
    style::{Color, Modifier},
};
use std::{
    ffi::c_void,
    mem::size_of,
    ptr::{null, null_mut},
    slice,
};
use unicode_width::UnicodeWidthStr;
use windows_sys::Win32::{
    Foundation::{HWND, POINT, RECT, SIZE},
    Graphics::Gdi::*,
    UI::WindowsAndMessaging::{ULW_ALPHA, UpdateLayeredWindow},
};

struct Dib {
    dc: HDC,
    bitmap: HBITMAP,
    old: HGDIOBJ,
    bits: *mut u32,
    width: i32,
    height: i32,
}

impl Dib {
    fn new(width: i32, height: i32) -> Result<Self> {
        ensure!(
            (1..=4096).contains(&width) && (1..=3072).contains(&height),
            "Window is too large."
        );
        let mut info = BITMAPINFO::default();
        info.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as u32;
        info.bmiHeader.biWidth = width;
        info.bmiHeader.biHeight = -height;
        info.bmiHeader.biPlanes = 1;
        info.bmiHeader.biBitCount = 32;
        info.bmiHeader.biCompression = BI_RGB;
        let mut bits: *mut c_void = null_mut();
        // GDI owns the section. It stays selected into a private memory DC until Drop.
        unsafe {
            let dc = CreateCompatibleDC(null_mut());
            ensure!(!dc.is_null(), "Cannot create a drawing context.");
            let bitmap = CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
            if bitmap.is_null() || bits.is_null() {
                DeleteDC(dc);
                anyhow::bail!("Cannot create a window surface.");
            }
            let old = SelectObject(dc, bitmap);
            Ok(Self {
                dc,
                bitmap,
                old,
                bits: bits.cast(),
                width,
                height,
            })
        }
    }

    fn pixels(&mut self) -> &mut [u32] {
        // Flush GDI's batched writes before direct access to the selected DIB.
        unsafe {
            GdiFlush();
            slice::from_raw_parts_mut(self.bits, (self.width * self.height) as usize)
        }
    }
}

impl Drop for Dib {
    fn drop(&mut self) {
        unsafe {
            SelectObject(self.dc, self.old);
            DeleteObject(self.bitmap);
            DeleteDC(self.dc);
        }
    }
}

pub(super) struct Surface {
    out: Dib,
    mask: Dib,
    text_mask: Dib,
    regular: HFONT,
    bold: HFONT,
    prior_font: HGDIOBJ,
    text: Option<text::Text>,
    pub cell: (i32, i32),
    pub dpi: u32,
    pub size: (i32, i32),
    pub points: i32,
}

fn font(points: i32, dpi: u32, bold: bool, family: &str) -> HFONT {
    let family = wide(family);
    unsafe {
        CreateFontW(
            -((points * dpi as i32 + 36) / 72),
            0,
            0,
            0,
            if bold {
                FW_BOLD as i32
            } else {
                FW_NORMAL as i32
            },
            0,
            0,
            0,
            DEFAULT_CHARSET.into(),
            OUT_DEFAULT_PRECIS.into(),
            CLIP_DEFAULT_PRECIS.into(),
            ANTIALIASED_QUALITY.into(),
            u32::from(FIXED_PITCH | FF_MODERN),
            family.as_ptr(),
        )
    }
}

// The packed u32 is BGRA in little endian. DWM expects premultiplied color.
fn pixel(rgb: [u8; 3], alpha: u8) -> u32 {
    let scale = |v: u8| u32::from(v) * u32::from(alpha) / 255;
    u32::from(alpha) << 24 | scale(rgb[0]) << 16 | scale(rgb[1]) << 8 | scale(rgb[2])
}

fn blend(src: u32, dst: u32, a: u8) -> u32 {
    let inverse = 255 - u32::from(a);
    let channel = |shift: u32| ((src >> shift) & 255) + ((dst >> shift) & 255) * inverse / 255;
    (channel(24) << 24) | (channel(16) << 16) | (channel(8) << 8) | channel(0)
}

// Make the Ratatui grid and meters join at cell edges even with substituted fonts.
fn cell_shape(dc: HDC, rect: RECT, label: &str) -> bool {
    let RECT {
        left,
        top,
        right,
        bottom,
    } = rect;
    let width = right - left;
    let height = bottom - top;
    let fill = |left, top, right, bottom, gray: u32| unsafe {
        SetDCBrushColor(dc, 0x010101 * gray);
        FillRect(
            dc,
            &RECT {
                left,
                top,
                right,
                bottom,
            },
            GetStockObject(DC_BRUSH),
        );
    };
    match label {
        "▀" => fill(left, top, right, top + (height + 1) / 2, 255),
        "▁" | "▂" | "▃" | "▄" | "▅" | "▆" | "▇" | "█" => {
            let eighths = label.chars().next().unwrap() as i32 - '▁' as i32 + 1;
            fill(
                left,
                bottom - (height * eighths + 7) / 8,
                right,
                bottom,
                255,
            )
        }
        "▉" | "▊" | "▋" | "▌" | "▍" | "▎" | "▏" => {
            let eighths = '▏' as i32 - label.chars().next().unwrap() as i32 + 1;
            fill(left, top, left + (width * eighths + 7) / 8, bottom, 255)
        }
        "░" | "▒" | "▓" => {
            let gray = (label.chars().next().unwrap() as u32 - '░' as u32 + 1) * 64;
            fill(left, top, right, bottom, gray)
        }
        _ => {
            let (west, east, north, south) = match label {
                "─" => (true, true, false, false),
                "│" => (false, false, true, true),
                "┌" | "╭" => (false, true, false, true),
                "┐" | "╮" => (true, false, false, true),
                "└" | "╰" => (false, true, true, false),
                "┘" | "╯" => (true, false, true, false),
                _ => return false,
            };
            let x = left + width / 2;
            let y = top + height / 2;
            let stroke = (height / 16).max(1).min(width);
            let x_end = (x + stroke).min(right);
            let y_end = (y + stroke).min(bottom);
            if west || east {
                fill(
                    if west { left } else { x },
                    y,
                    if east { right } else { x_end },
                    y_end,
                    255,
                );
            }
            if north || south {
                fill(
                    x,
                    if north { top } else { y },
                    x_end,
                    if south { bottom } else { y_end },
                    255,
                );
            }
        }
    }
    true
}

const ANSI: [[u8; 3]; 16] = [
    [0, 0, 0],
    [185, 40, 44],
    [87, 166, 60],
    [174, 142, 42],
    [56, 103, 214],
    [155, 82, 177],
    [35, 152, 172],
    [205, 204, 212],
    [115, 114, 128],
    [253, 112, 120],
    [166, 232, 105],
    [255, 217, 110],
    [119, 170, 254],
    [224, 153, 250],
    [158, 234, 255],
    [255, 255, 255],
];

fn color(c: Color, fallback: [u8; 3]) -> [u8; 3] {
    use Color::*;
    match c {
        Reset => fallback,
        Rgb(r, g, b) => [r, g, b],
        Indexed(i @ 0..=15) => ANSI[i as usize],
        Indexed(i @ 16..=231) => {
            let i = i - 16;
            let v = |i| if i == 0 { 0 } else { 55 + 40 * i };
            [v(i / 36), v(i / 6 % 6), v(i % 6)]
        }
        Indexed(i) => [8 + (i - 232) * 10; 3],
        Black => ANSI[0],
        Red => ANSI[1],
        Green => ANSI[2],
        Yellow => ANSI[3],
        Blue => ANSI[4],
        Magenta => ANSI[5],
        Cyan => ANSI[6],
        Gray => ANSI[7],
        DarkGray => ANSI[8],
        LightRed => ANSI[9],
        LightGreen => ANSI[10],
        LightYellow => ANSI[11],
        LightBlue => ANSI[12],
        LightMagenta => ANSI[13],
        LightCyan => ANSI[14],
        White => ANSI[15],
    }
}

pub(super) fn alpha(percent: u8) -> u8 {
    (u16::from(percent) * 255 / 100) as u8
}

impl Surface {
    pub fn new(size: (i32, i32), points: i32, dpi: u32) -> Result<Self> {
        let out = Dib::new(size.0, size.1)?;
        let mask = Dib::new(size.0, size.1)?;
        let text_mask = Dib::new(size.0, size.1)?;
        let text = text::Text::new(points, dpi).ok();
        let family = if text.as_ref().is_some_and(|t| t.cascadia) {
            "Cascadia Mono"
        } else {
            "Consolas"
        };
        let regular = font(points, dpi, false, family);
        let bold = font(points, dpi, true, family);
        if regular.is_null() || bold.is_null() {
            unsafe {
                DeleteObject(regular);
                DeleteObject(bold);
            }
            anyhow::bail!("Cannot load the desktop font.");
        }
        // The mask DC uses grayscale antialiasing so alpha remains channel independent.
        let mut metrics = TEXTMETRICW::default();
        let prior_font = unsafe {
            let prior = SelectObject(mask.dc, regular);
            SetBkMode(mask.dc, TRANSPARENT as i32);
            SetTextColor(mask.dc, 0x00ff_ffff);
            GetTextMetricsW(mask.dc, &mut metrics);
            prior
        };
        Ok(Self {
            out,
            mask,
            text_mask,
            regular,
            bold,
            prior_font,
            text,
            dpi,
            size,
            points,
            cell: (
                metrics.tmAveCharWidth.max(1),
                (metrics.tmHeight + metrics.tmExternalLeading).max(1),
            ),
        })
    }

    pub fn draw(
        &mut self,
        hwnd: HWND,
        body: &Buffer,
        header: &str,
        profile: Profile,
        light: bool,
    ) -> Result<()> {
        let (width, height) = self.size;
        let (cw, ch) = self.cell;
        let bg = if light { [248, 247, 255] } else { [21, 19, 41] };
        let fg = if light { [26, 20, 52] } else { [243, 241, 255] };
        let bar = if light { [222, 216, 243] } else { [36, 29, 65] };
        // Completely clear backgrounds still have an interactive title bar.
        let back = alpha(profile.background);
        let ink = alpha(profile.ink);
        let title_height = ch * 2;
        let stride = width as usize;
        self.out.pixels().fill(pixel(bg, back));
        self.out.pixels()[..(title_height.min(height) * width) as usize].fill(pixel(bar, 255));
        self.mask.pixels().fill(0);
        let mut text = Vec::new();
        let close = (width - cw * CLOSE_CELLS).max(0);
        let menu = (close - cw * MENU_CELLS).max(0);
        let bottom = title_height.min(height);
        self.glyph(0, 0, menu, bottom, header, true, &mut text);
        self.glyph(menu, 0, close, bottom, " [Menu]", true, &mut text);
        self.glyph(close, 0, width, bottom, " [X]", true, &mut text);
        for y in 0..body.area.height {
            let mut x = 0;
            while x < body.area.width {
                let c = &body[(x, y)];
                let px = i32::from(x) * cw;
                let py = title_height + i32::from(y) * ch;
                let steps = c.symbol().width().clamp(1, 2) as u16;
                let end = x.saturating_add(steps).min(body.area.width);
                if px < width && py < height && c.symbol() != " " && !c.symbol().is_empty() {
                    self.glyph(
                        px,
                        py,
                        (i32::from(end) * cw).min(width),
                        (py + ch).min(height),
                        c.symbol(),
                        c.modifier.contains(Modifier::BOLD),
                        &mut text,
                    );
                }
                x = end;
            }
        }
        // Direct2D owns its target pixels; keep GDI cell shapes in a separate mask.
        if let Some(renderer) = &self.text {
            let bounds = RECT {
                left: 0,
                top: 0,
                right: width,
                bottom: height,
            };
            if renderer
                .draw(
                    windows::Win32::Graphics::Gdi::HDC(self.text_mask.dc),
                    bounds,
                    &text,
                )
                .is_err()
            {
                self.text = None;
            } else {
                let text_pixels = self.text_mask.pixels();
                for (shape, text) in self.mask.pixels().iter_mut().zip(text_pixels) {
                    *shape = (*shape & 255).max(*text & 255);
                }
            }
        }
        if self.text.is_none() {
            for (bounds, label, bold) in &text {
                unsafe {
                    SelectObject(self.mask.dc, if *bold { self.bold } else { self.regular });
                    ExtTextOutW(
                        self.mask.dc,
                        bounds.left,
                        bounds.top,
                        ETO_CLIPPED,
                        bounds,
                        label.as_ptr(),
                        label.len() as u32,
                        null(),
                    );
                }
            }
        }
        let mask = self.mask.pixels();
        let out = self.out.pixels();
        let mix = |dst, coverage, rgb, opacity| {
            if coverage == 0 {
                return dst;
            }
            let a = (u16::from(opacity) * (coverage & 255) as u16 / 255) as u8;
            blend(pixel(rgb, a), dst, a)
        };
        for j in 0..(title_height.min(height) * width) as usize {
            out[j] = mix(out[j], mask[j], fg, ink);
        }
        for y in 0..body.area.height {
            let mut x = 0;
            while x < body.area.width {
                let c = &body[(x, y)];
                let (mut f, mut b) = (color(c.fg, fg), color(c.bg, bg));
                let reverse = c.modifier.contains(Modifier::REVERSED);
                if reverse {
                    std::mem::swap(&mut f, &mut b);
                }
                let end = x
                    .saturating_add(c.symbol().width().clamp(1, 2) as u16)
                    .min(body.area.width);
                let set_bg = pixel(b, back);
                let px = i32::from(x) * cw;
                let py = title_height + i32::from(y) * ch;
                for yy in py..(py + ch).min(height) {
                    let row = yy as usize * stride;
                    for xx in px..(i32::from(end) * cw).min(width) {
                        let j = row + xx as usize;
                        out[j] = mix(set_bg, mask[j], f, ink);
                    }
                }
                x = end;
            }
        }
        let blend = BLENDFUNCTION {
            BlendOp: AC_SRC_OVER as u8,
            BlendFlags: 0,
            SourceConstantAlpha: alpha(profile.whole),
            AlphaFormat: AC_SRC_ALPHA as u8,
        };
        let size = SIZE {
            cx: width,
            cy: height,
        };
        let source = POINT::default();
        // No destination position is specified. The compositor keeps the window's position.
        ensure!(
            unsafe {
                UpdateLayeredWindow(
                    hwnd,
                    null_mut(),
                    null(),
                    &size,
                    self.out.dc,
                    &source,
                    0,
                    &blend,
                    ULW_ALPHA,
                )
            } != 0,
            "Cannot update the desktop window: {}",
            std::io::Error::last_os_error()
        );
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    fn glyph(
        &mut self,
        x: i32,
        y: i32,
        right: i32,
        bottom: i32,
        label: &str,
        bold: bool,
        text: &mut Vec<(RECT, Vec<u16>, bool)>,
    ) {
        let bounds = RECT {
            left: x,
            top: y,
            right,
            bottom,
        };
        if cell_shape(self.mask.dc, bounds, label) {
            return;
        }
        text.push((bounds, label.encode_utf16().collect(), bold));
    }
}

impl Drop for Surface {
    fn drop(&mut self) {
        // Release the DC render target before its bound text-mask DC.
        self.text.take();
        unsafe {
            SelectObject(self.mask.dc, self.prior_font);
            DeleteObject(self.regular);
            DeleteObject(self.bold);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn directwrite_produces_grayscale_coverage_inside_the_cell() {
        for dpi in [96, 144, 192] {
            let mut mask = Dib::new(128, 64).unwrap();
            let renderer = text::Text::new(12, dpi).unwrap();
            let cell = RECT {
                left: 4,
                top: 4,
                right: 112,
                bottom: 56,
            };
            renderer
                .draw(
                    windows::Win32::Graphics::Gdi::HDC(mask.dc),
                    RECT {
                        left: 0,
                        top: 0,
                        right: 128,
                        bottom: 64,
                    },
                    &[(cell, "Aa09 日".encode_utf16().collect(), false)],
                )
                .unwrap();
            let mut has_edge = false;
            for (i, &pixel) in mask.pixels().iter().enumerate() {
                let [b, g, r, _] = pixel.to_le_bytes();
                assert_eq!((b, g), (g, r));
                let x = (i % 128) as i32;
                let y = (i / 128) as i32;
                if x < cell.left || x >= cell.right || y < cell.top || y >= cell.bottom {
                    assert_eq!(b, 0);
                }
                has_edge |= b > 0 && b < 255;
            }
            assert!(has_edge, "no antialiasing at {dpi} DPI");
        }
    }

    #[test]
    fn background_and_glyph_alpha_are_independent() {
        let ink = pixel([255, 40, 20], 128);
        assert_eq!(blend(ink, pixel([30, 60, 90], 0), 128), ink);
        assert_eq!(blend(ink, pixel([30, 60, 90], 255), 128) >> 24, 255);
    }
}
