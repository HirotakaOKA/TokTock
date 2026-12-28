#[path = "text.rs"]
mod text;

use super::{
    CLOSE_CELLS, MENU_CELLS,
    preferences::{BackgroundEffect, Profile},
    wide,
};
use crate::tui::render::{NativeActivityState, NativeCellRect, NativeFrame, NativeOverlay};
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
    Foundation::{FreeLibrary, HMODULE, HWND, POINT, RECT, SIZE},
    Graphics::Gdi::*,
    System::LibraryLoader::{GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW},
    UI::WindowsAndMessaging::{ULW_ALPHA, UpdateLayeredWindow},
};

const DWMWA_SYSTEMBACKDROP_TYPE: u32 = 38;
const DWMSBT_NONE: i32 = 1;
const DWMSBT_TRANSIENTWINDOW: i32 = 3;
const GLASS_MINIMUM_BUILD: u32 = 22_621;

type DwmSetWindowAttribute = unsafe extern "system" fn(HWND, u32, *const c_void, u32) -> i32;

#[link(name = "advapi32")]
unsafe extern "system" {
    fn RegGetValueW(
        key: *mut c_void,
        sub_key: *const u16,
        value: *const u16,
        flags: u32,
        value_type: *mut u32,
        data: *mut c_void,
        data_size: *mut u32,
    ) -> i32;
}

pub(super) struct BackdropStatus {
    pub effective: Option<BackgroundEffect>,
    pub message: String,
}

struct DwmApi {
    module: HMODULE,
    set: DwmSetWindowAttribute,
}

impl DwmApi {
    unsafe fn load() -> Option<Self> {
        let module = unsafe {
            LoadLibraryExW(
                wide("dwmapi.dll").as_ptr(),
                null_mut(),
                LOAD_LIBRARY_SEARCH_SYSTEM32,
            )
        };
        if module.is_null() {
            return None;
        }
        let set = unsafe { GetProcAddress(module, c"DwmSetWindowAttribute".as_ptr().cast()) };
        match set {
            Some(set) => Some(Self {
                module,
                set: unsafe {
                    std::mem::transmute::<unsafe extern "system" fn() -> isize, DwmSetWindowAttribute>(
                        set,
                    )
                },
            }),
            None => {
                unsafe { FreeLibrary(module) };
                None
            }
        }
    }
}

impl Drop for DwmApi {
    fn drop(&mut self) {
        unsafe { FreeLibrary(self.module) };
    }
}

fn windows_build() -> Option<u32> {
    // Use the public registry API. If the value is absent, keep Clear.
    let mut digits = [0u16; 16];
    let mut bytes = size_of::<[u16; 16]>() as u32;
    let code = unsafe {
        RegGetValueW(
            (0x8000_0002u32 as i32 as isize) as *mut c_void, // HKEY_LOCAL_MACHINE
            wide(r"SOFTWARE\Microsoft\Windows NT\CurrentVersion").as_ptr(),
            wide("CurrentBuildNumber").as_ptr(),
            0x0000_0002, // RRF_RT_REG_SZ
            null_mut(),
            digits.as_mut_ptr().cast(),
            &mut bytes,
        )
    };
    if code != 0 {
        return None;
    }
    let end = digits.iter().position(|&digit| digit == 0)?;
    String::from_utf16(&digits[..end]).ok()?.parse().ok()
}

fn transparency_effects(value: Option<u32>) -> Option<bool> {
    value.map(|value| value != 0)
}

fn current_user_key() -> *mut c_void {
    (0x8000_0001u32 as i32 as isize) as *mut c_void
}

fn transparency_registry_read_at(
    key: *mut c_void,
    sub_key: &str,
    name: &str,
) -> (i32, Option<bool>) {
    let sub_key = wide(sub_key);
    let name = wide(name);
    let mut enabled = 0u32;
    let mut size = size_of::<u32>() as u32;
    let result = unsafe {
        RegGetValueW(
            key,
            sub_key.as_ptr(),
            name.as_ptr(),
            0x0000_0010,
            null_mut(),
            (&mut enabled as *mut u32).cast(),
            &mut size,
        )
    };
    let value = (result == 0 && size == size_of::<u32>() as u32)
        .then(|| transparency_effects(Some(enabled)))
        .flatten();
    (result, value)
}

fn transparency_registry_read() -> (i32, Option<bool>) {
    transparency_registry_read_at(
        current_user_key(),
        "Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize",
        "EnableTransparency",
    )
}

fn windows_transparency_effects() -> Option<bool> {
    transparency_registry_read().1
}

fn clear_result(
    build: Option<u32>,
    may_have_glass: &mut bool,
    set: impl Fn(i32) -> i32,
) -> BackdropStatus {
    if !*may_have_glass {
        return BackdropStatus {
            effective: Some(BackgroundEffect::Clear),
            message: if build.is_some_and(|build| build < GLASS_MINIMUM_BUILD) {
                "Clear active; system backdrops are unsupported on this Windows build".into()
            } else {
                "Clear active".into()
            },
        };
    }
    if build.is_some_and(|build| build < GLASS_MINIMUM_BUILD) {
        // A live backdrop could only have been set on a supported build; keep
        // the conservative state when version detection later becomes unclear.
        return BackdropStatus {
            effective: None,
            message: "Cannot confirm Clear; system backdrops are unsupported on this Windows build"
                .into(),
        };
    }

    let first = set(DWMSBT_NONE);
    if first >= 0 {
        *may_have_glass = false;
        return BackdropStatus {
            effective: Some(BackgroundEffect::Clear),
            message: "Clear active".into(),
        };
    }

    let retry = set(DWMSBT_NONE);
    if retry >= 0 {
        *may_have_glass = false;
    }
    BackdropStatus {
        effective: (retry >= 0).then_some(BackgroundEffect::Clear),
        message: if retry >= 0 {
            format!(
                "Clear active: reset retry succeeded after HRESULT 0x{:08X}",
                first as u32
            )
        } else {
            format!(
                "Clear reset failed (HRESULT 0x{:08X}); retry failed (HRESULT 0x{:08X})",
                first as u32, retry as u32
            )
        },
    }
}

pub(super) fn backdrop_result_for_hwnd(
    requested: BackgroundEffect,
    build: Option<u32>,
    transparency: Option<bool>,
    may_have_glass: &mut bool,
    set: impl Fn(i32) -> i32,
) -> BackdropStatus {
    if requested == BackgroundEffect::Clear {
        return clear_result(build, may_have_glass, set);
    }
    let failure = if build.is_none_or(|build| build < GLASS_MINIMUM_BUILD) {
        match build {
            Some(build) => format!("Glass requires Windows build 22621 (found {build})"),
            None => "Windows version is unavailable".into(),
        }
    } else if transparency != Some(true) {
        match transparency {
            Some(false) => "Windows Transparency effects are disabled".into(),
            None => "Windows Transparency effects setting is unavailable".into(),
            Some(true) => unreachable!(),
        }
    } else {
        let result = set(DWMSBT_TRANSIENTWINDOW);
        if result >= 0 {
            *may_have_glass = true;
            return BackdropStatus {
                effective: Some(BackgroundEffect::Glass),
                message:
                    "Glass preview active; visual appearance is unverified after layered drawing"
                        .into(),
            };
        }
        format!("Windows rejected Glass (HRESULT 0x{:08X})", result as u32)
    };
    let mut reset = clear_result(build, may_have_glass, set);
    reset.message = if reset.effective == Some(BackgroundEffect::Clear) {
        format!("{}; Glass not applied: {failure}", reset.message)
    } else {
        format!("Glass not applied: {failure}; {}", reset.message)
    };
    reset
}

#[cfg(test)]
fn backdrop_result(
    requested: BackgroundEffect,
    build: Option<u32>,
    transparency: Option<bool>,
    set: impl Fn(i32) -> i32,
) -> BackdropStatus {
    let mut may_have_glass = !build.is_some_and(|build| build < GLASS_MINIMUM_BUILD);
    backdrop_result_for_hwnd(requested, build, transparency, &mut may_have_glass, set)
}

fn api_unavailable_for_hwnd(requested: BackgroundEffect, may_have_glass: bool) -> BackdropStatus {
    BackdropStatus {
        effective: (!may_have_glass).then_some(BackgroundEffect::Clear),
        message: if may_have_glass {
            "Clear reset failed: DWM background API is unavailable".into()
        } else if requested == BackgroundEffect::Clear {
            "Clear active: DWM background API is unavailable".into()
        } else {
            "Glass unavailable; Clear active: DWM background API is unavailable".into()
        },
    }
}

#[cfg(test)]
fn api_unavailable(requested: BackgroundEffect) -> BackdropStatus {
    api_unavailable_for_hwnd(requested, false)
}

pub(super) fn apply_backdrop(
    hwnd: HWND,
    requested: BackgroundEffect,
    may_have_glass: &mut bool,
) -> BackdropStatus {
    if requested == BackgroundEffect::Clear && !*may_have_glass {
        return BackdropStatus {
            effective: Some(requested),
            message: "Clear active".into(),
        };
    }
    let Some(api) = (unsafe { DwmApi::load() }) else {
        return api_unavailable_for_hwnd(requested, *may_have_glass);
    };
    backdrop_result_for_hwnd(
        requested,
        windows_build(),
        windows_transparency_effects(),
        may_have_glass,
        |value| unsafe {
            (api.set)(
                hwnd,
                DWMWA_SYSTEMBACKDROP_TYPE,
                (&value as *const i32).cast(),
                size_of::<i32>() as u32,
            )
        },
    )
}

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

pub(super) struct NativeDraw<'a> {
    pub base_bg: Color,
    pub frame: Option<&'a NativeFrame>,
    pub generation: u64,
}

pub(super) struct Surface {
    out: Dib,
    mask: Dib,
    text_mask: Dib,
    regular: HFONT,
    bold: HFONT,
    prior_font: HGDIOBJ,
    title_font: HFONT,
    pub title_cw: i32,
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

fn stacked_pixel(mask: u32, lower: [u8; 3], upper: [u8; 3], ink: u8) -> u32 {
    pixel(if mask & 255 == 0 { upper } else { lower }, ink)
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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct PixelRect {
    left: i32,
    top: i32,
    right: i32,
    bottom: i32,
}

struct NativePlan {
    shapes: Vec<text::Shape>,
    masks: Vec<PixelRect>,
}

fn rgba(rgb: [u8; 3], alpha: u8) -> [f32; 4] {
    [
        f32::from(rgb[0]) / 255.0,
        f32::from(rgb[1]) / 255.0,
        f32::from(rgb[2]) / 255.0,
        f32::from(alpha) / 255.0,
    ]
}

fn pixel_rect(rect: NativeCellRect, cell: (i32, i32), title: i32) -> PixelRect {
    PixelRect {
        left: rect.x * cell.0,
        top: title + rect.y * cell.1,
        right: (rect.x + rect.width) * cell.0,
        bottom: title + (rect.y + rect.height) * cell.1,
    }
}

fn clip_array(rect: PixelRect, size: (i32, i32)) -> [f32; 4] {
    [
        rect.left.clamp(0, size.0) as f32,
        rect.top.clamp(0, size.1) as f32,
        rect.right.clamp(0, size.0) as f32,
        rect.bottom.clamp(0, size.1) as f32,
    ]
}

fn native_plan(
    frame: &NativeFrame,
    size: (i32, i32),
    title: i32,
    fg: [u8; 3],
    ink: u8,
) -> NativePlan {
    let mut shapes = Vec::new();
    let mut masks = Vec::new();
    let scale = frame.dpi as f32 / 96.0;
    for overlay in &frame.overlays {
        match overlay {
            NativeOverlay::Demand {
                bounds,
                clip,
                model,
                colors,
            } => {
                let bounds = pixel_rect(*bounds, frame.cell, title);
                let clip = pixel_rect(*clip, frame.cell, title);
                let visible = PixelRect {
                    left: bounds.left.max(clip.left).max(0),
                    top: bounds.top.max(clip.top).max(0),
                    right: bounds.right.min(clip.right).min(size.0),
                    bottom: bounds.bottom.min(clip.bottom).min(size.1),
                };
                if visible.right <= visible.left || visible.bottom <= visible.top {
                    continue;
                }
                masks.push(visible);
                let clip = clip_array(clip, size);
                let point = |point: crate::tui::render::demand_chart::PlotPoint| {
                    [
                        bounds.left as f32
                            + point.x as f32 * (bounds.right - bounds.left - 1).max(0) as f32,
                        bounds.top as f32
                            + (1.0 - point.y as f32)
                                * (bounds.bottom - bounds.top - 1).max(0) as f32,
                    ]
                };
                let grid = rgba(color(colors[2], fg), ink / 3);
                for step in 0..=4 {
                    let amount = step as f32 / 4.0;
                    let y =
                        bounds.top as f32 + amount * (bounds.bottom - bounds.top - 1).max(0) as f32;
                    shapes.push(text::Shape::Line {
                        clip,
                        from: [bounds.left as f32, y],
                        to: [(bounds.right - 1) as f32, y],
                        color: grid,
                        width: scale.max(1.0),
                        dashed: false,
                    });
                }
                for &(fraction, major) in &model.grid {
                    let x = bounds.left as f32
                        + fraction as f32 * (bounds.right - bounds.left - 1).max(0) as f32;
                    shapes.push(text::Shape::Line {
                        clip,
                        from: [x, bounds.top as f32],
                        to: [x, (bounds.bottom - 1) as f32],
                        color: if major {
                            grid
                        } else {
                            rgba(color(colors[2], fg), ink / 5)
                        },
                        width: scale.max(1.0),
                        dashed: !major,
                    });
                }
                if let Some((from, to)) = model.projection {
                    shapes.push(text::Shape::Line {
                        clip,
                        from: point(from),
                        to: point(to),
                        color: rgba(color(colors[1], fg), ink),
                        width: 1.25 * scale,
                        dashed: true,
                    });
                }
                let observed = rgba(color(colors[0], fg), ink);
                for path in &model.observed {
                    for pair in path.windows(2) {
                        shapes.push(text::Shape::Line {
                            clip,
                            from: point(pair[0]),
                            to: point(pair[1]),
                            color: observed,
                            width: 1.25 * scale,
                            dashed: false,
                        });
                    }
                }
                for single in &model.singles {
                    let [x, y] = point(*single);
                    shapes.push(text::Shape::Rect {
                        clip,
                        rect: [x - scale, y - scale, x + scale, y + scale],
                        color: observed,
                        width: scale,
                        fill: true,
                    });
                }
                let now = bounds.left as f32
                    + model.now as f32 * (bounds.right - bounds.left - 1).max(0) as f32;
                shapes.push(text::Shape::Line {
                    clip,
                    from: [now, bounds.top as f32],
                    to: [now, (bounds.bottom - 1) as f32],
                    color: rgba(color(colors[1], fg), ink),
                    width: scale.max(1.0),
                    dashed: false,
                });
            }
            NativeOverlay::Activity {
                clip,
                metrics,
                cells,
                labels,
                colors,
            } => {
                let clip = pixel_rect(*clip, frame.cell, title);
                let shape_clip = clip_array(clip, size);
                let opacity = |percent: u16| (u16::from(ink) * percent / 100) as u8;
                let is_header_row = |row: i32| {
                    labels
                        .iter()
                        .any(|label| (label.base_y - 3..label.base_y).contains(&row))
                };
                let mut header_bands = labels
                    .iter()
                    .map(|label| {
                        (
                            title + (label.base_y - 3) * frame.cell.1,
                            title + label.base_y * frame.cell.1,
                        )
                    })
                    .collect::<Vec<_>>();
                header_bands.sort_unstable();
                header_bands.dedup();
                let shape_clip_without_headers = |rect: [f32; 4]| {
                    let mut visible = shape_clip;
                    for (top, bottom) in &header_bands {
                        let (top, bottom) = (*top as f32, *bottom as f32);
                        if rect[1] >= top && rect[1] < bottom {
                            if rect[3] <= bottom {
                                return None;
                            }
                            visible[1] = visible[1].max(bottom);
                        } else if rect[1] < top && rect[3] > top {
                            visible[3] = visible[3].min(top);
                        }
                    }
                    (visible[2] > visible[0] && visible[3] > visible[1]).then_some(visible)
                };
                for cell in cells {
                    let left = cell.base_x * frame.cell.0 + cell.x_offset_px;
                    let top = title + cell.base_y * frame.cell.1 + cell.y_offset_px;
                    let rect = [
                        left as f32,
                        top as f32,
                        (left + metrics.side_px) as f32,
                        (top + metrics.side_px) as f32,
                    ];
                    let fallback = PixelRect {
                        left: (cell.fallback_x * frame.cell.0).max(clip.left).max(0),
                        top: (title + cell.fallback_y * frame.cell.1)
                            .max(clip.top)
                            .max(0),
                        right: ((cell.fallback_x + 1) * frame.cell.0)
                            .min(clip.right)
                            .min(size.0),
                        bottom: (title + (cell.fallback_y + 1) * frame.cell.1)
                            .min(clip.bottom)
                            .min(size.1),
                    };
                    if fallback.right > fallback.left
                        && fallback.bottom > fallback.top
                        && !is_header_row(cell.fallback_y)
                    {
                        masks.push(fallback);
                    }
                    if rect[0] >= shape_clip[2]
                        || rect[1] >= shape_clip[3]
                        || rect[2] <= shape_clip[0]
                        || rect[3] <= shape_clip[1]
                    {
                        continue;
                    }
                    let Some(visible_clip) = shape_clip_without_headers(rect) else {
                        continue;
                    };
                    let (index, fill, opacity) = match cell.state {
                        NativeActivityState::Missing => (0, false, ink),
                        NativeActivityState::Zero => (1, true, opacity(18)),
                        NativeActivityState::Positive(level) => (
                            2 + level.min(3),
                            true,
                            opacity([38, 56, 76, 100][level.min(3)]),
                        ),
                    };
                    shapes.push(text::Shape::Rect {
                        clip: visible_clip,
                        rect,
                        color: rgba(color(colors[index], fg), opacity),
                        width: scale.max(1.0),
                        fill,
                    });
                }
                for label in labels {
                    let top = title + label.base_y * frame.cell.1 + label.y_offset_px;
                    let fallback = PixelRect {
                        left: clip.left.max(0),
                        top: (title + label.fallback_y * frame.cell.1)
                            .max(clip.top)
                            .max(0),
                        right: (clip.left + 3 * frame.cell.0).min(clip.right).min(size.0),
                        bottom: (title + (label.fallback_y + 1) * frame.cell.1)
                            .min(clip.bottom)
                            .min(size.1),
                    };
                    if fallback.right > fallback.left
                        && fallback.bottom > fallback.top
                        && !is_header_row(label.fallback_y)
                    {
                        masks.push(fallback);
                    }
                    let label_top = top as f32 + (metrics.side_px - metrics.pitch_px) as f32 / 2.0;
                    let rect = [
                        clip.left as f32 + scale,
                        label_top,
                        (clip.left + 3 * frame.cell.0) as f32,
                        label_top + metrics.pitch_px as f32,
                    ];
                    if rect[0] < shape_clip[2]
                        && rect[1] < shape_clip[3]
                        && rect[2] > shape_clip[0]
                        && rect[3] > shape_clip[1]
                        && let Some(visible_clip) = shape_clip_without_headers(rect)
                    {
                        shapes.push(text::Shape::Text {
                            clip: visible_clip,
                            rect,
                            color: rgba(color(colors[0], fg), ink),
                            text: label.text.to_owned(),
                        });
                    }
                }
            }
        }
    }
    NativePlan { shapes, masks }
}

trait NativePainter {
    fn clear(&mut self);
    fn paint(&mut self, shapes: &[text::Shape], fail_after_first: bool) -> Result<bool>;
    fn pixels(&mut self) -> &mut [u32];
}

#[derive(Clone, Copy)]
struct NativeCompose {
    generation: u64,
    cell: (i32, i32),
    dpi: u32,
    size: (i32, i32),
    title: i32,
    fg: [u8; 3],
    ink: u8,
    fail_after_first: bool,
}

#[derive(Clone, Copy)]
struct CellCompose<'a> {
    base_bg: Color,
    body: &'a Buffer,
    size: (i32, i32),
    cell: (i32, i32),
    title: i32,
    bg: [u8; 3],
    fg: [u8; 3],
    back: u8,
    ink: u8,
}

struct D2dPainter<'a> {
    dib: &'a mut Dib,
    renderer: &'a text::Text,
    size: (i32, i32),
}

impl NativePainter for D2dPainter<'_> {
    fn clear(&mut self) {
        self.dib.pixels().fill(0);
    }

    fn paint(&mut self, shapes: &[text::Shape], fail_after_first: bool) -> Result<bool> {
        Ok(self.renderer.draw_native(
            windows::Win32::Graphics::Gdi::HDC(self.dib.dc),
            RECT {
                left: 0,
                top: 0,
                right: self.size.0,
                bottom: self.size.1,
            },
            shapes,
            fail_after_first,
        )?)
    }

    fn pixels(&mut self) -> &mut [u32] {
        self.dib.pixels()
    }
}

fn compose_native<P: NativePainter>(
    candidate: &mut Option<&NativeFrame>,
    args: NativeCompose,
    mask: &mut [u32],
    painter: &mut P,
) -> bool {
    let Some(frame) = candidate.take() else {
        return false;
    };
    if !frame.matches(args.generation, args.cell, args.dpi) {
        return false;
    }
    let plan = native_plan(frame, args.size, args.title, args.fg, args.ink);
    if plan.shapes.is_empty() && plan.masks.is_empty() {
        return false;
    }
    painter.clear();
    if !matches!(painter.paint(&plan.shapes, args.fail_after_first), Ok(true)) {
        painter.clear();
        return false;
    }
    let stride = args.size.0 as usize;
    for rect in plan.masks {
        for y in rect.top.max(0)..rect.bottom.min(args.size.1) {
            for x in rect.left.max(0)..rect.right.min(args.size.0) {
                mask[y as usize * stride + x as usize] = 0;
            }
        }
    }
    true
}

fn compose_cells(args: CellCompose<'_>, out: &mut [u32], mask: &[u32]) {
    let (width, height) = args.size;
    let (cw, ch) = args.cell;
    let stride = width as usize;
    let mix = |dst, coverage, rgb, opacity| {
        if coverage == 0 {
            return dst;
        }
        let a = (u16::from(opacity) * (coverage & 255) as u16 / 255) as u8;
        blend(pixel(rgb, a), dst, a)
    };
    for j in 0..(args.title.min(height) * width) as usize {
        out[j] = mix(out[j], mask[j], args.fg, args.ink);
    }
    for y in 0..args.body.area.height {
        let mut x = 0;
        while x < args.body.area.width {
            let c = &args.body[(x, y)];
            let (mut f, mut b) = (color(c.fg, args.fg), color(c.bg, args.bg));
            if c.modifier.contains(Modifier::REVERSED) {
                std::mem::swap(&mut f, &mut b);
            }
            let end = x
                .saturating_add(c.symbol().width().clamp(1, 2) as u16)
                .min(args.body.area.width);
            // Both halves of an Overview stack are ink, even on a transparent background.
            let stacked = c.symbol() == "▄" && c.bg != Color::Reset && c.bg != args.base_bg;
            let set_bg = pixel(b, args.back);
            let px = i32::from(x) * cw;
            let py = args.title + i32::from(y) * ch;
            for yy in py..(py + ch).min(height) {
                let row = yy as usize * stride;
                for xx in px..(i32::from(end) * cw).min(width) {
                    let j = row + xx as usize;
                    out[j] = if stacked {
                        stacked_pixel(mask[j], f, b, args.ink)
                    } else {
                        mix(set_bg, mask[j], f, args.ink)
                    };
                }
            }
            x = end;
        }
    }
}

fn compose_output<P: NativePainter>(
    candidate: &mut Option<&NativeFrame>,
    native: NativeCompose,
    cells: CellCompose<'_>,
    out: &mut [u32],
    mask: &mut [u32],
    painter: &mut P,
) -> bool {
    let committed = compose_native(candidate, native, mask, painter);
    compose_cells(cells, out, mask);
    if committed {
        for (dst, src) in out.iter_mut().zip(painter.pixels()) {
            let a = ((*src >> 24) & 255) as u8;
            if a != 0 {
                *dst = blend(*src, *dst, a);
            }
        }
    }
    committed
}

#[cfg(debug_assertions)]
fn fail_native_once() -> bool {
    use std::sync::atomic::{AtomicBool, Ordering};
    static USED: AtomicBool = AtomicBool::new(false);
    std::env::var("TOKTOCK_DEBUG_FAIL_NATIVE_CHART").as_deref() == Ok("once")
        && USED
            .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .is_ok()
}

#[cfg(not(debug_assertions))]
fn fail_native_once() -> bool {
    false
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
        // The top bar carries the only recovery hint in a click-through window.
        // Keep room for both lines even at 300 DIP with a large body font.
        let title_font = font(points.min(10), dpi, true, family);
        if regular.is_null() || bold.is_null() || title_font.is_null() {
            unsafe {
                DeleteObject(regular);
                DeleteObject(bold);
                DeleteObject(title_font);
            }
            anyhow::bail!("Cannot load the desktop font.");
        }
        // The mask DC uses grayscale antialiasing so alpha remains channel independent.
        let mut metrics = TEXTMETRICW::default();
        let mut title_metrics = TEXTMETRICW::default();
        let prior_font = unsafe {
            let prior = SelectObject(mask.dc, title_font);
            GetTextMetricsW(mask.dc, &mut title_metrics);
            SelectObject(mask.dc, regular);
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
            title_font,
            title_cw: title_metrics.tmAveCharWidth.max(1),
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
        native: NativeDraw<'_>,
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
        self.out.pixels().fill(pixel(bg, back));
        self.out.pixels()[..(title_height.min(height) * width) as usize].fill(pixel(bar, 255));
        self.mask.pixels().fill(0);
        let mut text = Vec::new();
        let close = (width - self.title_cw * CLOSE_CELLS).max(0);
        let menu = (close - self.title_cw * MENU_CELLS).max(0);
        let bottom = title_height.min(height);
        unsafe { SelectObject(self.mask.dc, self.title_font) };
        let title = |left, top, right, bottom, label: &str| {
            let mut bounds = RECT {
                left,
                top,
                right,
                bottom,
            };
            let mut label = wide(label);
            unsafe {
                DrawTextW(
                    self.mask.dc,
                    label.as_mut_ptr(),
                    -1,
                    &mut bounds,
                    DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX,
                );
            }
        };
        if let Some((first, second)) = header.split_once('\n') {
            title(0, 0, menu, ch, first);
            title(0, ch, menu, bottom, second);
        } else {
            title(0, 0, menu, bottom, header);
        }
        title(menu, 0, close, bottom, " [Menu]");
        title(close, 0, width, bottom, " [X]");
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
        let cells = CellCompose {
            base_bg: native.base_bg,
            body,
            size: self.size,
            cell: self.cell,
            title: title_height,
            bg,
            fg,
            back,
            ink,
        };
        if let Some(renderer) = self.text.as_ref() {
            let mut candidate = native.frame;
            let mut painter = D2dPainter {
                dib: &mut self.text_mask,
                renderer,
                size: self.size,
            };
            compose_output(
                &mut candidate,
                NativeCompose {
                    generation: native.generation,
                    cell: self.cell,
                    dpi: self.dpi,
                    size: self.size,
                    title: title_height,
                    fg,
                    ink,
                    fail_after_first: native.frame.is_some() && fail_native_once(),
                },
                cells,
                self.out.pixels(),
                self.mask.pixels(),
                &mut painter,
            );
        } else {
            compose_cells(cells, self.out.pixels(), self.mask.pixels());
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
            DeleteObject(self.title_font);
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
    fn directwrite_text_is_stable_when_its_dib_and_brush_are_reused_for_native_shapes() {
        let size = (128, 64);
        let mut dib = Dib::new(size.0, size.1).unwrap();
        let renderer = text::Text::new(12, 96).unwrap();
        let bounds = RECT {
            left: 0,
            top: 0,
            right: size.0,
            bottom: size.1,
        };
        let text_bounds = RECT {
            left: 4,
            top: 4,
            right: 124,
            bottom: 60,
        };
        let draw_text = |renderer: &text::Text, dib: &mut Dib| {
            renderer
                .draw(
                    windows::Win32::Graphics::Gdi::HDC(dib.dc),
                    bounds,
                    &[(text_bounds, "Stable text".encode_utf16().collect(), false)],
                )
                .unwrap();
            dib.pixels().to_vec()
        };
        let baseline = draw_text(&renderer, &mut dib);
        let covered = baseline.iter().filter(|pixel| (**pixel & 255) != 0).count();
        assert!(covered > 20, "baseline text has insufficient coverage");
        assert!(baseline.iter().any(|pixel| (*pixel & 255) > 200));
        assert!(
            baseline
                .iter()
                .filter(|pixel| (**pixel & 255) != 0)
                .all(|pixel| {
                    let [b, g, r, _] = pixel.to_le_bytes();
                    b == g && g == r
                })
        );

        let shapes = [
            text::Shape::Rect {
                clip: [0.0, 0.0, size.0 as f32, size.1 as f32],
                rect: [8.0, 8.0, 120.0, 56.0],
                color: [0.8, 0.4, 0.05, 0.5],
                width: 1.0,
                fill: true,
            },
            text::Shape::Line {
                clip: [0.0, 0.0, size.0 as f32, size.1 as f32],
                from: [0.0, 0.0],
                to: [127.0, 63.0],
                color: [0.2, 0.1, 0.05, 0.25],
                width: 1.0,
                dashed: false,
            },
        ];
        let draw_native = |renderer: &text::Text, dib: &mut Dib, fail| {
            let result = renderer
                .draw_native(
                    windows::Win32::Graphics::Gdi::HDC(dib.dc),
                    bounds,
                    &shapes,
                    fail,
                )
                .unwrap();
            let colored = dib.pixels().iter().any(|pixel| {
                let [b, _, r, a] = pixel.to_le_bytes();
                b < r && a > 0 && a < 255
            });
            assert!(
                colored,
                "native draw produced no translucent colored pixels"
            );
            result
        };

        assert!(draw_native(&renderer, &mut dib, false));
        assert_eq!(draw_text(&renderer, &mut dib), baseline);
        assert!(!draw_native(&renderer, &mut dib, true));
        assert_eq!(draw_text(&renderer, &mut dib), baseline);
        assert!(draw_native(&renderer, &mut dib, false));
        assert_eq!(draw_text(&renderer, &mut dib), baseline);
    }

    #[test]
    fn activity_weekdays_fit_without_directwrite_clipping_at_14pt() {
        let temp = tempfile::tempdir().unwrap();
        let home = crate::config::Home::at(temp.path().to_owned()).unwrap();
        let mut cfg = crate::config::Config::default();
        cfg.collectors.codex.enabled = false;
        cfg.collectors.claude_code.enabled = false;
        crate::scan::scan(&home, &cfg, false).unwrap();
        let mut app = crate::tui::state::App::new(cfg, false);
        app.selection.activity = true;
        app.data = Some(crate::tui::snapshot(&home, &app.cfg, app.selection.clone()).unwrap());
        app.page = crate::tui::state::Page::Activity;
        app.desktop_colors = true;
        let days = &mut app.data.as_mut().unwrap().activity_days;
        days.clear();
        for day in 0_i64..364 {
            let start = jiff::Timestamp::UNIX_EPOCH + jiff::SignedDuration::from_hours(day * 24);
            days.push(crate::aggregate::Bucket {
                start,
                end: start + jiff::SignedDuration::from_hours(24),
                total: day + 1,
                events: 1,
            });
        }

        for (dpi, cell) in [(96, (11, 25)), (120, (13, 30))] {
            let (width, height) = (80, 30);
            let scope = crate::tui::render::native_scope(u64::from(dpi), cell, dpi);
            let mut terminal =
                ratatui::Terminal::new(ratatui::backend::TestBackend::new(width, height)).unwrap();
            terminal
                .draw(|frame| {
                    crate::tui::render::draw_phase(frame, &mut app, None);
                })
                .unwrap();
            let body = terminal.backend().buffer();
            let frame = scope.finish().unwrap();
            let NativeOverlay::Activity {
                clip,
                metrics,
                cells,
                labels,
                ..
            } = &frame.overlays[0]
            else {
                panic!("missing activity overlay");
            };
            let size = (i32::from(width) * cell.0, i32::from(height) * cell.1);
            let plan = native_plan(&frame, size, 0, [243, 241, 255], 255);
            let base_y = labels
                .iter()
                .map(|label| label.base_y)
                .find(|base_y| {
                    labels
                        .iter()
                        .filter(|label| label.base_y == *base_y)
                        .count()
                        == 7
                        && *base_y >= clip.y + 3
                        && *base_y + 6 < clip.y + clip.height
                })
                .unwrap();
            let header = (0..width)
                .map(|x| body[(x, (base_y - 3) as u16)].symbol())
                .collect::<String>();
            assert!(header.contains(" to ") && header.chars().any(|value| value.is_ascii_digit()));
            let renderer = text::Text::new(14, dpi).unwrap();

            for label in labels.iter().filter(|label| label.base_y == base_y) {
                let square_top = label.base_y * cell.1 + label.y_offset_px;
                let square_center = square_top as f32 + metrics.side_px as f32 / 2.0;
                assert!(cells.iter().any(|native_cell| {
                    native_cell.base_y == label.base_y
                        && native_cell.y_offset_px == label.y_offset_px
                }));
                let shape = plan
                    .shapes
                    .iter()
                    .find(|shape| match shape {
                        text::Shape::Text { rect, text, .. } => {
                            text == label.text && (rect[1] + rect[3]) / 2.0 == square_center
                        }
                        _ => false,
                    })
                    .unwrap();
                let text::Shape::Text {
                    clip: actual_clip,
                    rect: actual_rect,
                    color,
                    text: value,
                } = shape
                else {
                    unreachable!();
                };
                assert_eq!((actual_rect[1] + actual_rect[3]) / 2.0, square_center);
                assert!(actual_rect[0] > 0.0 && actual_rect[2] < size.0 as f32);
                assert!(actual_rect[1] > 0.0 && actual_rect[3] < size.1 as f32);

                let render = |shape: text::Shape| {
                    let mut dib = Dib::new(size.0, size.1).unwrap();
                    assert!(
                        renderer
                            .draw_native(
                                windows::Win32::Graphics::Gdi::HDC(dib.dc),
                                RECT {
                                    left: 0,
                                    top: 0,
                                    right: size.0,
                                    bottom: size.1,
                                },
                                &[shape],
                                false,
                            )
                            .unwrap()
                    );
                    dib.pixels().to_vec()
                };
                let actual = render(shape.clone());
                let margin = cell.1 as f32;
                let reference = render(text::Shape::Text {
                    clip: [0.0, 0.0, size.0 as f32, size.1 as f32],
                    rect: [
                        actual_rect[0],
                        actual_rect[1] - margin,
                        actual_rect[2] + 3.0 * cell.0 as f32,
                        actual_rect[3] + margin,
                    ],
                    color: *color,
                    text: value.clone(),
                });
                let ink = reference
                    .iter()
                    .enumerate()
                    .filter(|(_, pixel)| **pixel != 0)
                    .map(|(index, _)| (index as i32 % size.0, index as i32 / size.0))
                    .collect::<Vec<_>>();
                assert!(!ink.is_empty(), "empty {} at {dpi} DPI", label.text);
                let bounds = ink.iter().fold(
                    (i32::MAX, i32::MAX, i32::MIN, i32::MIN),
                    |(left, top, right, bottom), (x, y)| {
                        (left.min(*x), top.min(*y), right.max(*x), bottom.max(*y))
                    },
                );
                assert!(
                    bounds.0 > 0
                        && bounds.1 > 0
                        && bounds.2 < actual_rect[2] as i32 - 1
                        && bounds.3 < actual_clip[3] as i32 - 1
                        && bounds.2 < size.0 - 1
                        && bounds.3 < size.1 - 1,
                    "{} touches its real bounds at {dpi} DPI: {bounds:?}",
                    label.text
                );
                assert!(
                    bounds.1 >= square_top && bounds.3 < square_top + metrics.side_px,
                    "{} invades another Activity row at {dpi} DPI: {bounds:?}",
                    label.text
                );
                assert_eq!(actual, reference, "clipped {} at {dpi} DPI", label.text);
            }
        }
    }

    #[test]
    fn background_and_glyph_alpha_are_independent() {
        let ink = pixel([255, 40, 20], 128);
        assert_eq!(blend(ink, pixel([30, 60, 90], 0), 128), ink);
        assert_eq!(blend(ink, pixel([30, 60, 90], 255), 128) >> 24, 255);
    }

    struct TestPainter {
        pixels: Vec<u32>,
        width: usize,
        paints: usize,
        fail: bool,
    }

    impl NativePainter for TestPainter {
        fn clear(&mut self) {
            self.pixels.fill(0);
        }

        fn paint(&mut self, shapes: &[text::Shape], fail_after_first: bool) -> Result<bool> {
            self.paints += 1;
            for (index, shape) in shapes.iter().enumerate() {
                let (bounds, clip, rgba) = match shape {
                    text::Shape::Line {
                        clip,
                        from,
                        to,
                        color,
                        ..
                    } => (
                        [
                            from[0].min(to[0]),
                            from[1].min(to[1]),
                            from[0].max(to[0]) + 1.0,
                            from[1].max(to[1]) + 1.0,
                        ],
                        *clip,
                        *color,
                    ),
                    text::Shape::Rect {
                        clip, rect, color, ..
                    } => (*rect, *clip, *color),
                    text::Shape::Text {
                        clip, rect, color, ..
                    } => (*rect, *clip, *color),
                };
                let left = bounds[0].max(clip[0]).ceil() as i32;
                let top = bounds[1].max(clip[1]).ceil() as i32;
                let right = bounds[2].min(clip[2]).floor() as i32;
                let bottom = bounds[3].min(clip[3]).floor() as i32;
                if right > left && bottom > top {
                    let alpha = (rgba[3] * 255.0).round().clamp(0.0, 255.0) as u8;
                    let rgb = [
                        (rgba[0] * 255.0).round().clamp(0.0, 255.0) as u8,
                        (rgba[1] * 255.0).round().clamp(0.0, 255.0) as u8,
                        (rgba[2] * 255.0).round().clamp(0.0, 255.0) as u8,
                    ];
                    if matches!(shape, text::Shape::Rect { fill: true, .. }) {
                        for y in top..bottom {
                            for x in left..right {
                                self.pixels[y as usize * self.width + x as usize] =
                                    pixel(rgb, alpha);
                            }
                        }
                    } else {
                        self.pixels[top as usize * self.width + left as usize] = pixel(rgb, alpha);
                    }
                }
                if index == 0 && (self.fail || fail_after_first) {
                    return Ok(false);
                }
            }
            Ok(true)
        }

        fn pixels(&mut self) -> &mut [u32] {
            &mut self.pixels
        }
    }

    fn native_test_frame(generation: u64, now: f64) -> NativeFrame {
        NativeFrame {
            generation,
            cell: (7, 14),
            dpi: 96,
            overlays: vec![NativeOverlay::Demand {
                bounds: NativeCellRect {
                    x: 0,
                    y: 0,
                    width: 4,
                    height: 5,
                },
                clip: NativeCellRect {
                    x: 0,
                    y: 0,
                    width: 4,
                    height: 5,
                },
                model: crate::tui::render::demand_chart::PlotModel {
                    grid: vec![],
                    started_at: 0,
                    ended_at: 1,
                    observed: vec![vec![
                        crate::tui::render::demand_chart::PlotPoint { x: 0.0, y: 0.0 },
                        crate::tui::render::demand_chart::PlotPoint { x: 1.0, y: 1.0 },
                    ]],
                    singles: Vec::new(),
                    projection: None,
                    now,
                    latest: None,
                },
                colors: [Color::White, Color::Gray, Color::DarkGray],
            }],
        }
    }

    #[derive(Clone, Copy)]
    struct OutputStyle {
        bg: [u8; 3],
        fg: [u8; 3],
        back: u8,
        ink: u8,
    }

    fn collected_demand() -> (NativeFrame, Buffer) {
        let mut cfg = crate::config::Config::default();
        cfg.quota.enabled = true;
        let mut app = crate::tui::state::App::new(cfg, false);
        app.page = crate::tui::state::Page::Demand;
        app.desktop_colors = true;
        let now = jiff::Timestamp::now().as_second();
        app.quota.captured_at = Some(now - 60);
        app.quota.weekly = Some(crate::quota::Window {
            used_percent: Some(40),
            window_duration_mins: Some(10080),
            resets_at: Some(now + 3600),
        });
        app.quota.short_term = Some(crate::quota::Window {
            used_percent: Some(20),
            window_duration_mins: Some(300),
            resets_at: Some(now + 1800),
        });
        let scope = crate::tui::render::native_scope(7, (7, 14), 96);
        let mut terminal =
            ratatui::Terminal::new(ratatui::backend::TestBackend::new(80, 24)).unwrap();
        terminal
            .draw(|frame| {
                crate::tui::render::draw_phase(frame, &mut app, None);
            })
            .unwrap();
        (scope.finish().unwrap(), terminal.backend().buffer().clone())
    }

    fn glyph_mask(body: &Buffer, size: (i32, i32), cell: (i32, i32), dpi: u32) -> Vec<u32> {
        let mut mask = Dib::new(size.0, size.1).unwrap();
        let renderer = text::Text::new(10, dpi).unwrap();
        let mut glyphs = Vec::new();
        for y in 0..body.area.height {
            let mut x = 0;
            while x < body.area.width {
                let value = &body[(x, y)];
                let steps = value.symbol().width().clamp(1, 2) as u16;
                let end = x.saturating_add(steps).min(body.area.width);
                if value.symbol() != " " && !value.symbol().is_empty() {
                    let bounds = RECT {
                        left: i32::from(x) * cell.0,
                        top: i32::from(y) * cell.1,
                        right: i32::from(end) * cell.0,
                        bottom: (i32::from(y) + 1) * cell.1,
                    };
                    if !cell_shape(mask.dc, bounds, value.symbol()) {
                        glyphs.push((
                            bounds,
                            value.symbol().encode_utf16().collect(),
                            value.modifier.contains(Modifier::BOLD),
                        ));
                    }
                }
                x = end;
            }
        }
        renderer
            .draw(
                windows::Win32::Graphics::Gdi::HDC(mask.dc),
                RECT {
                    left: 0,
                    top: 0,
                    right: size.0,
                    bottom: size.1,
                },
                &glyphs,
            )
            .unwrap();
        mask.pixels().to_vec()
    }

    fn native_output(
        frame: &NativeFrame,
        body: &Buffer,
        include: bool,
        fail: bool,
        generation: u64,
        style: OutputStyle,
    ) -> (bool, Vec<u32>, Vec<u32>, usize, bool) {
        let OutputStyle { bg, fg, back, ink } = style;
        let size = (
            i32::from(body.area.width) * frame.cell.0,
            i32::from(body.area.height) * frame.cell.1,
        );
        let mut out = vec![pixel(bg, back); (size.0 * size.1) as usize];
        let mut mask = glyph_mask(body, size, frame.cell, frame.dpi);
        let mut painter = TestPainter {
            pixels: vec![0; out.len()],
            width: size.0 as usize,
            paints: 0,
            fail,
        };
        let mut candidate = include.then_some(frame);
        let committed = compose_output(
            &mut candidate,
            NativeCompose {
                generation,
                cell: frame.cell,
                dpi: frame.dpi,
                size,
                title: 0,
                fg,
                ink,
                fail_after_first: false,
            },
            CellCompose {
                base_bg: Color::Reset,
                body,
                size,
                cell: frame.cell,
                title: 0,
                bg,
                fg,
                back,
                ink,
            },
            &mut out,
            &mut mask,
            &mut painter,
        );
        (committed, out, mask, painter.paints, candidate.is_none())
    }

    #[test]
    fn native_transaction_matches_final_production_output_across_failure_and_recovery() {
        for (bg, fg, back, ink, colors) in [
            (
                [21, 19, 41],
                [243, 241, 255],
                255,
                255,
                [Color::White, Color::Gray, Color::DarkGray],
            ),
            (
                [248, 247, 255],
                [26, 20, 52],
                191,
                128,
                [Color::Black, Color::DarkGray, Color::Gray],
            ),
            (
                [0, 0, 0],
                [255, 255, 255],
                255,
                255,
                [Color::White, Color::White, Color::DarkGray],
            ),
            (
                [21, 19, 41],
                [243, 241, 255],
                191,
                255,
                [Color::Reset, Color::Reset, Color::Reset],
            ),
        ] {
            let (mut frame, body) = collected_demand();
            assert!(body.content().iter().any(|cell| {
                cell.symbol()
                    .chars()
                    .any(|value| ('\u{2800}'..='\u{28ff}').contains(&value))
            }));
            for overlay in &mut frame.overlays {
                let NativeOverlay::Demand {
                    colors: frame_colors,
                    ..
                } = overlay
                else {
                    unreachable!();
                };
                *frame_colors = colors;
            }

            let style = OutputStyle { bg, fg, back, ink };
            let baseline = native_output(&frame, &body, false, false, 7, style);
            assert!(baseline.2.iter().any(|coverage| coverage & 255 != 0));
            let failed = native_output(&frame, &body, true, true, 7, style);
            assert!(!failed.0);
            assert_eq!(failed.1, baseline.1);
            assert_eq!(failed.2, baseline.2);
            assert_eq!(failed.3, 1);
            assert!(failed.4);

            let success = native_output(&frame, &body, true, false, 7, style);
            assert!(success.0);
            assert_ne!(success.1, baseline.1);
            assert!(success.2.contains(&0));
            assert_eq!(success.3, 1);
            assert!(success.4);

            let recovered = native_output(&frame, &body, true, false, 7, style);
            assert_eq!(recovered.1, success.1);
            assert_eq!(recovered.2, success.2);
            assert_eq!(usize::from(recovered.0), 1);

            let stale = native_output(&frame, &body, true, false, 8, style);
            assert!(!stale.0);
            assert_eq!(stale.1, baseline.1);
            assert_eq!(stale.2, baseline.2);
            assert_eq!(stale.3, 0);
            assert!(stale.4);
        }
    }

    #[test]
    fn direct2d_demand_intersections_keep_native_priority() {
        let mut frame = native_test_frame(1, 0.5);
        frame.cell = (16, 16);
        let NativeOverlay::Demand { model, colors, .. } = &mut frame.overlays[0] else {
            unreachable!();
        };
        model.observed = vec![vec![
            crate::tui::render::demand_chart::PlotPoint { x: 0.2, y: 0.5 },
            crate::tui::render::demand_chart::PlotPoint { x: 0.4, y: 0.5 },
            crate::tui::render::demand_chart::PlotPoint { x: 0.5, y: 0.25 },
            crate::tui::render::demand_chart::PlotPoint { x: 0.7, y: 0.25 },
        ]];
        model.singles = vec![
            crate::tui::render::demand_chart::PlotPoint { x: 0.85, y: 0.5 },
            crate::tui::render::demand_chart::PlotPoint {
                x: 50.5 / 63.0,
                y: 0.5,
            },
        ];
        model.projection = Some((
            crate::tui::render::demand_chart::PlotPoint { x: 0.0, y: 0.5 },
            crate::tui::render::demand_chart::PlotPoint { x: 1.0, y: 0.5 },
        ));
        *colors = [
            Color::Rgb(255, 0, 0),
            Color::Rgb(0, 255, 0),
            Color::Rgb(0, 0, 255),
        ];

        let size = (64, 64);
        let renderer = text::Text::new(10, 96).unwrap();
        let render = |frame: &NativeFrame| {
            let plan = native_plan(frame, size, 0, [255; 3], 255);
            let mut dib = Dib::new(size.0, size.1).unwrap();
            assert!(
                renderer
                    .draw_native(
                        windows::Win32::Graphics::Gdi::HDC(dib.dc),
                        RECT {
                            left: 0,
                            top: 0,
                            right: size.0,
                            bottom: size.1,
                        },
                        &plan.shapes,
                        false,
                    )
                    .unwrap()
            );
            dib.pixels().to_vec()
        };
        let rgb = |pixels: &[u32], x: usize, y: usize| {
            let [b, g, r, _] = pixels[y * size.0 as usize + x].to_le_bytes();
            [r, g, b]
        };
        let red = |pixels: &[u32], x, y| {
            let [r, g, b] = rgb(pixels, x, y);
            r > g.saturating_mul(2) && r > b.saturating_mul(2)
        };
        let green = |pixels: &[u32], x, y| {
            let [r, g, b] = rgb(pixels, x, y);
            g > r.saturating_mul(2) && g > b.saturating_mul(2)
        };

        let mut prediction_only = frame.clone();
        let NativeOverlay::Demand { model, .. } = &mut prediction_only.overlays[0] else {
            unreachable!();
        };
        model.observed.clear();
        model.singles.clear();
        let prediction_pixels = render(&prediction_only);
        let pixels = render(&frame);
        for (x, description) in [(20, "observed line"), (50, "observed single")] {
            assert!(
                green(&prediction_pixels, x, 39),
                "prediction control missing at x={x}"
            );
            assert!(
                red(&pixels, x, 39),
                "{description} did not cover the prediction"
            );
        }
        assert!(red(&pixels, 24, 39), "observed line endpoint disappeared");
        assert!(red(&pixels, 54, 39), "observed single point disappeared");
        assert!(
            green(&pixels, 40, 39),
            "prediction-only segment disappeared from the combined image"
        );

        let mut observation_only = frame.clone();
        let NativeOverlay::Demand { model, .. } = &mut observation_only.overlays[0] else {
            unreachable!();
        };
        model.now = 0.0;
        let observation_pixels = render(&observation_only);
        assert!(
            red(&observation_pixels, 31, 59),
            "observation control missing"
        );
        assert!(
            green(&pixels, 31, 59),
            "current line did not cover the observation"
        );
    }

    #[test]
    fn demand_coordinates_cover_endpoints_clips_scroll_title_and_distinct_dpi() {
        for (dpi, cell) in [(96, (7, 14)), (144, (10, 21)), (192, (14, 28))] {
            for now in [0.0, 1.0] {
                let mut frame = native_test_frame(1, now);
                frame.dpi = dpi;
                frame.cell = cell;
                let NativeOverlay::Demand { model, .. } = &mut frame.overlays[0] else {
                    unreachable!();
                };
                model.projection = Some((
                    crate::tui::render::demand_chart::PlotPoint { x: 0.0, y: 1.0 },
                    crate::tui::render::demand_chart::PlotPoint { x: 1.0, y: 0.0 },
                ));
                let size = (4 * cell.0, 5 * cell.1);
                let plan = native_plan(&frame, size, 0, [255; 3], 255);
                let text::Shape::Line {
                    from: projected_from,
                    to: projected_to,
                    dashed,
                    ..
                } = &plan.shapes[5]
                else {
                    panic!("projection primitive is not a line");
                };
                assert!(*dashed);
                assert_eq!(*projected_from, [0.0, 0.0]);
                assert_eq!(*projected_to, [(size.0 - 1) as f32, (size.1 - 1) as f32]);
                let text::Shape::Line {
                    from: observed_from,
                    to: observed_to,
                    ..
                } = &plan.shapes[6]
                else {
                    panic!("observed primitive is not a line");
                };
                assert_eq!(*observed_from, [0.0, (size.1 - 1) as f32]);
                assert_eq!(*observed_to, [(size.0 - 1) as f32, 0.0]);
                let text::Shape::Line { from, to, .. } = plan.shapes.last().unwrap() else {
                    panic!("now primitive is not a line");
                };
                let expected_x = if now == 0.0 { 0.0 } else { (size.0 - 1) as f32 };
                assert_eq!((from[0], to[0]), (expected_x, expected_x));
                assert_eq!((from[1], to[1]), (0.0, (size.1 - 1) as f32));
            }
        }

        let shape_clip = |shape: &text::Shape| match shape {
            text::Shape::Line { clip, .. }
            | text::Shape::Rect { clip, .. }
            | text::Shape::Text { clip, .. } => *clip,
        };
        for (clip, expected) in [
            (
                NativeCellRect {
                    x: 1,
                    y: 0,
                    width: 3,
                    height: 5,
                },
                [7.0, 28.0, 28.0, 98.0],
            ),
            (
                NativeCellRect {
                    x: 0,
                    y: 0,
                    width: 3,
                    height: 5,
                },
                [0.0, 28.0, 21.0, 98.0],
            ),
            (
                NativeCellRect {
                    x: 0,
                    y: 1,
                    width: 4,
                    height: 4,
                },
                [0.0, 42.0, 28.0, 98.0],
            ),
            (
                NativeCellRect {
                    x: 0,
                    y: 0,
                    width: 4,
                    height: 4,
                },
                [0.0, 28.0, 28.0, 84.0],
            ),
        ] {
            let mut frame = native_test_frame(1, 0.0);
            let NativeOverlay::Demand {
                clip: frame_clip, ..
            } = &mut frame.overlays[0]
            else {
                unreachable!();
            };
            *frame_clip = clip;
            let plan = native_plan(&frame, (28, 98), 28, [255; 3], 255);
            assert_eq!(shape_clip(&plan.shapes[0]), expected);
        }

        let mut scrolled = native_test_frame(1, 0.0);
        let NativeOverlay::Demand { bounds, .. } = &mut scrolled.overlays[0] else {
            unreachable!();
        };
        bounds.y = -1;
        let plan = native_plan(&scrolled, (28, 98), 28, [255; 3], 255);
        let text::Shape::Line { from, to, .. } = &plan.shapes[5] else {
            panic!("scrolled observed primitive is not a line");
        };
        assert_eq!((*from, *to), ([0.0, 83.0], [27.0, 14.0]));

        let mut invisible = native_test_frame(7, 1.0);
        let NativeOverlay::Demand { bounds, .. } = &mut invisible.overlays[0] else {
            unreachable!();
        };
        bounds.y = -6;
        let style = OutputStyle {
            bg: [21, 19, 41],
            fg: [243, 241, 255],
            back: 255,
            ink: 255,
        };
        let body = Buffer::empty(ratatui::layout::Rect::new(0, 0, 4, 5));
        let baseline = native_output(&invisible, &body, false, false, 7, style);
        let composed = native_output(&invisible, &body, true, false, 7, style);
        assert_eq!(composed.1, baseline.1);
        assert_eq!(composed.2, baseline.2);
    }

    #[test]
    fn activity_coordinates_cover_dpi_partial_visibility_and_all_equality_edges() {
        for (dpi, cell) in [(96, (7, 14)), (144, (10, 21)), (192, (14, 28))] {
            let title = cell.1 * 2;
            let scale = f64::from(dpi) / 96.0;
            let side_px = cell.1;
            let gap_px = (2.5 * scale).round() as i32;
            let make_frame = |clip| NativeFrame {
                generation: 1,
                cell,
                dpi,
                overlays: vec![NativeOverlay::Activity {
                    clip,
                    metrics: crate::tui::render::NativeActivityMetrics {
                        side_px,
                        gap_px,
                        pitch_px: side_px + gap_px,
                    },
                    cells: vec![crate::tui::render::NativeActivityCell {
                        base_x: 1,
                        x_offset_px: 2 * cell.0 - side_px,
                        fallback_x: 1,
                        base_y: 1,
                        y_offset_px: 0,
                        fallback_y: 1,
                        state: NativeActivityState::Positive(2),
                    }],
                    labels: Vec::new(),
                    colors: [Color::Gray; 6],
                }],
            };
            let full_clip = NativeCellRect {
                x: 0,
                y: 0,
                width: 8,
                height: 8,
            };
            let full_size = (cell.0 * 8, title + cell.1 * 8);
            let expected_rect = [
                (3 * cell.0 - side_px) as f32,
                (title + cell.1) as f32,
                (3 * cell.0) as f32,
                (title + 2 * cell.1) as f32,
            ];
            let full = native_plan(&make_frame(full_clip), full_size, title, [255; 3], 255);
            let text::Shape::Rect { rect, clip, .. } = &full.shapes[0] else {
                panic!("activity primitive is not a rectangle");
            };
            assert_eq!(*rect, expected_rect);
            assert_eq!(
                *clip,
                [0.0, title as f32, (cell.0 * 8) as f32, full_size.1 as f32]
            );
            assert_eq!(f64::from(side_px) / scale, 14.0);
            assert!((2.0..=3.0).contains(&(f64::from(gap_px) / scale)));

            let partial = native_plan(
                &make_frame(NativeCellRect { x: 2, ..full_clip }),
                (full_size.0, title + 2 * cell.1 - 1),
                title,
                [255; 3],
                255,
            );
            assert_eq!(partial.shapes.len(), 1);
            let text::Shape::Rect { clip, .. } = &partial.shapes[0] else {
                unreachable!();
            };
            assert_eq!(clip[0], (2 * cell.0) as f32);
            assert_eq!(clip[3], (title + 2 * cell.1 - 1) as f32);

            for (clip, size, masks_fallback) in [
                (NativeCellRect { x: 3, ..full_clip }, full_size, false),
                (NativeCellRect { y: 2, ..full_clip }, full_size, false),
                (full_clip, (3 * cell.0 - side_px, full_size.1), false),
                (full_clip, (full_size.0, title + cell.1), false),
            ] {
                let invisible = native_plan(&make_frame(clip), size, title, [255; 3], 255);
                assert!(invisible.shapes.is_empty());
                assert_eq!(!invisible.masks.is_empty(), masks_fallback);
            }
        }
    }

    #[test]
    fn activity_direct2d_output_distinguishes_missing_zero_and_four_positive_levels() {
        let make_frame = |colors| NativeFrame {
            generation: 1,
            cell: (20, 20),
            dpi: 96,
            overlays: vec![NativeOverlay::Activity {
                clip: NativeCellRect {
                    x: 0,
                    y: 0,
                    width: 6,
                    height: 1,
                },
                metrics: crate::tui::render::NativeActivityMetrics {
                    side_px: 14,
                    gap_px: 3,
                    pitch_px: 17,
                },
                cells: [
                    NativeActivityState::Missing,
                    NativeActivityState::Zero,
                    NativeActivityState::Positive(0),
                    NativeActivityState::Positive(1),
                    NativeActivityState::Positive(2),
                    NativeActivityState::Positive(3),
                ]
                .into_iter()
                .enumerate()
                .map(|(x, state)| crate::tui::render::NativeActivityCell {
                    base_x: x as i32,
                    x_offset_px: 0,
                    fallback_x: x as i32,
                    base_y: 0,
                    y_offset_px: 0,
                    fallback_y: 0,
                    state,
                })
                .collect(),
                labels: Vec::new(),
                colors,
            }],
        };
        let render = |frame: &NativeFrame| {
            let size = (120, 20);
            let plan = native_plan(frame, size, 0, [255; 3], 255);
            let mut dib = Dib::new(size.0, size.1).unwrap();
            let renderer = text::Text::new(10, 96).unwrap();
            assert!(
                renderer
                    .draw_native(
                        windows::Win32::Graphics::Gdi::HDC(dib.dc),
                        RECT {
                            left: 0,
                            top: 0,
                            right: size.0,
                            bottom: size.1,
                        },
                        &plan.shapes,
                        false,
                    )
                    .unwrap()
            );
            dib.pixels().to_vec()
        };
        let rgb = |pixels: &[u32], x: usize, y: usize| {
            let [b, g, r, _] = pixels[y * 120 + x].to_le_bytes();
            [r, g, b]
        };
        let luminance = |value: [u8; 3]| value.into_iter().map(u16::from).sum::<u16>();

        let mono = render(&make_frame([Color::Reset; 6]));
        assert_eq!(rgb(&mono, 7, 7), [0; 3]);
        assert!(mono[..20 * 20].iter().any(|pixel| *pixel != 0));
        let mono_levels = (1..6)
            .map(|x| luminance(rgb(&mono, x * 20 + 7, 7)))
            .collect::<Vec<_>>();
        assert!(mono_levels.windows(2).all(|pair| pair[0] < pair[1]));

        let accent = Color::Rgb(80, 180, 240);
        let color = render(&make_frame([
            Color::Rgb(150, 150, 150),
            Color::Rgb(150, 150, 150),
            accent,
            accent,
            accent,
            accent,
        ]));
        let color_levels = (1..6)
            .map(|x| luminance(rgb(&color, x * 20 + 7, 7)))
            .collect::<Vec<_>>();
        assert!(color_levels.windows(2).all(|pair| pair[0] < pair[1]));
        for x in 2..6 {
            let [r, g, b] = rgb(&color, x * 20 + 7, 7);
            assert!(b > g && g > r);
        }
    }

    #[test]
    fn activity_output_keeps_last_weekday_out_of_the_next_label_band() {
        let temp = tempfile::tempdir().unwrap();
        let home = crate::config::Home::at(temp.path().to_owned()).unwrap();
        let mut cfg = crate::config::Config::default();
        cfg.collectors.codex.enabled = false;
        cfg.collectors.claude_code.enabled = false;
        crate::scan::scan(&home, &cfg, false).unwrap();
        let mut app = crate::tui::state::App::new(cfg, false);
        app.selection.activity = true;
        app.data = Some(crate::tui::snapshot(&home, &app.cfg, app.selection.clone()).unwrap());
        app.page = crate::tui::state::Page::Activity;
        app.desktop_colors = true;
        let days = &mut app.data.as_mut().unwrap().activity_days;
        days.clear();
        for day in 0_i64..364 {
            let start = jiff::Timestamp::UNIX_EPOCH + jiff::SignedDuration::from_hours(day * 24);
            days.push(crate::aggregate::Bucket {
                start,
                end: start + jiff::SignedDuration::from_hours(24),
                total: day + 1,
                events: 1,
            });
        }

        for (dpi, cell) in [
            (96, (7, 14)),
            (96, (8, 17)),
            (96, (11, 25)),
            (120, (10, 22)),
            (120, (13, 30)),
            (144, (10, 21)),
            (192, (14, 28)),
        ] {
            for width in [18, 80] {
                let scope =
                    crate::tui::render::native_scope(u64::from(dpi) + u64::from(width), cell, dpi);
                let mut terminal =
                    ratatui::Terminal::new(ratatui::backend::TestBackend::new(width, 100)).unwrap();
                terminal
                    .draw(|frame| {
                        crate::tui::render::draw_phase(frame, &mut app, None);
                    })
                    .unwrap();
                let body = terminal.backend().buffer().clone();
                let frame = scope.finish().unwrap();
                let NativeOverlay::Activity {
                    clip,
                    metrics,
                    cells,
                    labels,
                    ..
                } = &frame.overlays[0]
                else {
                    panic!("missing activity overlay");
                };
                let mut chunk_rows = cells.iter().map(|cell| cell.base_y).collect::<Vec<_>>();
                chunk_rows.sort_unstable();
                chunk_rows.dedup();
                assert!(chunk_rows.len() > 1);

                let size = (i32::from(width) * cell.0, 100 * cell.1);
                let plan = native_plan(&frame, size, 0, [243, 241, 255], 255);
                for label in labels {
                    let square_center = (label.base_y * cell.1 + label.y_offset_px) as f32
                        + metrics.side_px as f32 / 2.0;
                    let clip_top = (clip.y * cell.1) as f32;
                    let clip_bottom = ((clip.y + clip.height) * cell.1) as f32;
                    if square_center < clip_top
                        || square_center >= clip_bottom
                        || square_center < 0.0
                        || square_center >= size.1 as f32
                    {
                        continue;
                    }
                    let text_center = plan.shapes.iter().find_map(|shape| match shape {
                        text::Shape::Text { rect, text, .. }
                            if text == label.text
                                && rect[1] <= square_center
                                && rect[3] >= square_center =>
                        {
                            Some((rect[1] + rect[3]) / 2.0)
                        }
                        _ => None,
                    });
                    assert_eq!(text_center, Some(square_center));
                }
                let style = OutputStyle {
                    bg: [21, 19, 41],
                    fg: [243, 241, 255],
                    back: 255,
                    ink: 255,
                };
                let baseline = native_output(&frame, &body, false, false, frame.generation, style);
                let composed = native_output(&frame, &body, true, false, frame.generation, style);

                let mut visible_pairs = 0;
                for rows in chunk_rows.windows(2) {
                    let label_row = rows[1] - 3;
                    if label_row < clip.y || label_row >= clip.y + clip.height {
                        continue;
                    }
                    visible_pairs += 1;
                    let label = (0..width)
                        .map(|x| body[(x, label_row as u16)].symbol())
                        .collect::<String>();
                    assert!(
                        label.contains(" to ")
                            && label.chars().any(|character| character.is_ascii_digit()),
                        "missing date-range label at {dpi} DPI, width {width}, row {label_row}: {label}"
                    );
                    let label_top = (label_row * cell.1) as f32;
                    let sunday = cells
                        .iter()
                        .find(|native_cell| {
                            native_cell.base_y == rows[0]
                                && native_cell.y_offset_px == 6 * metrics.pitch_px
                        })
                        .unwrap();
                    let expected_rect = [
                        (sunday.base_x * cell.0 + sunday.x_offset_px) as f32,
                        (sunday.base_y * cell.1 + sunday.y_offset_px) as f32,
                        (sunday.base_x * cell.0 + sunday.x_offset_px + metrics.side_px) as f32,
                        (sunday.base_y * cell.1 + sunday.y_offset_px + metrics.side_px) as f32,
                    ];
                    let sunday_rect = plan
                        .shapes
                        .iter()
                        .find_map(|shape| match shape {
                            text::Shape::Rect { rect, .. } if *rect == expected_rect => Some(*rect),
                            _ => None,
                        })
                        .unwrap();
                    assert_eq!(sunday_rect[3] - sunday_rect[1], metrics.side_px as f32);
                    assert!(sunday_rect[3] <= label_top, "{dpi} DPI, width {width}");
                    assert!((sunday_rect[1] as usize..sunday_rect[3] as usize).all(|y| {
                        (sunday_rect[0] as usize..sunday_rect[2] as usize).any(|x| {
                            let index = y * size.0 as usize + x;
                            composed.1[index] != baseline.1[index]
                        })
                    }));
                    let start = label_row as usize * cell.1 as usize * size.0 as usize;
                    let end = start + cell.1 as usize * size.0 as usize;
                    assert_eq!(
                        &composed.1[start..end],
                        &baseline.1[start..end],
                        "native pixels entered label band at {dpi} DPI, width {width}"
                    );
                }
                assert!(visible_pairs > 0);
                assert_ne!(composed.1, baseline.1);
            }
        }
    }

    #[test]
    fn activity_scroll_masks_offscreen_fallbacks_and_keeps_the_next_chunk() {
        let temp = tempfile::tempdir().unwrap();
        let home = crate::config::Home::at(temp.path().to_owned()).unwrap();
        let mut cfg = crate::config::Config::default();
        cfg.collectors.codex.enabled = false;
        cfg.collectors.claude_code.enabled = false;
        crate::scan::scan(&home, &cfg, false).unwrap();
        let mut app = crate::tui::state::App::new(cfg, false);
        app.selection.activity = true;
        app.data = Some(crate::tui::snapshot(&home, &app.cfg, app.selection.clone()).unwrap());
        app.page = crate::tui::state::Page::Activity;
        app.desktop_colors = true;
        let days = &mut app.data.as_mut().unwrap().activity_days;
        days.clear();
        for day in 0_i64..364 {
            let start = jiff::Timestamp::UNIX_EPOCH + jiff::SignedDuration::from_hours(day * 24);
            days.push(crate::aggregate::Bucket {
                start,
                end: start + jiff::SignedDuration::from_hours(24),
                total: day + 1,
                events: i64::from(day % 4 != 0),
            });
        }

        let (width, height, cell, dpi) = (18, 20, (13, 30), 120);
        let style = OutputStyle {
            bg: [21, 19, 41],
            fg: [243, 241, 255],
            back: 255,
            ink: 255,
        };
        let mut saw_scrolls = Vec::new();
        let mut saw_hidden_weekend = false;
        let mut saw_hidden_missing = false;
        let mut checked_partial_output = 0;
        let mut checked_boundary_output = 0;
        let mut checked_invisible_output = 0;
        let mut checked_next_chunk_output = 0;

        for requested_scroll in 0..=60 {
            app.scroll = requested_scroll;
            let scope = crate::tui::render::native_scope(requested_scroll as u64 + 1, cell, dpi);
            let mut terminal =
                ratatui::Terminal::new(ratatui::backend::TestBackend::new(width, height)).unwrap();
            terminal
                .draw(|frame| {
                    crate::tui::render::draw_phase(frame, &mut app, None);
                })
                .unwrap();
            let body = terminal.backend().buffer().clone();
            let Some(frame) = scope.finish() else {
                continue;
            };
            saw_scrolls.push(app.scroll);
            let NativeOverlay::Activity {
                clip,
                metrics,
                cells,
                labels,
                ..
            } = &frame.overlays[0]
            else {
                panic!("missing activity overlay");
            };
            let clip_top = clip.y * cell.1;
            let clip_bottom = (clip.y + clip.height) * cell.1;
            let visible = |top: i32, bottom: i32| top < clip_bottom && bottom > clip_top;
            let fully_visible = |top: i32, bottom: i32| top >= clip_top && bottom <= clip_bottom;
            let hidden_labels = labels
                .iter()
                .filter(|label| {
                    let top = label.base_y * cell.1
                        + label.y_offset_px
                        + (metrics.side_px - metrics.pitch_px) / 2;
                    let fallback_visible =
                        label.fallback_y >= clip.y && label.fallback_y < clip.y + clip.height;
                    let fallback_text = fallback_visible.then(|| {
                        (0..3)
                            .map(|offset| {
                                body[((clip.x + offset) as u16, label.fallback_y as u16)].symbol()
                            })
                            .collect::<String>()
                    });
                    fallback_visible
                        && !visible(top, top + metrics.pitch_px)
                        && matches!(label.text, "Sat" | "Sun")
                        && fallback_text.as_deref() == Some(label.text)
                })
                .collect::<Vec<_>>();
            let hidden_cells = cells
                .iter()
                .filter(|native_cell| {
                    let top = native_cell.base_y * cell.1 + native_cell.y_offset_px;
                    native_cell.fallback_y >= clip.y
                        && native_cell.fallback_y < clip.y + clip.height
                        && !visible(top, top + metrics.side_px)
                        && native_cell.state == NativeActivityState::Missing
                        && body[(native_cell.fallback_x as u16, native_cell.fallback_y as u16)]
                            .symbol()
                            == "□"
                })
                .collect::<Vec<_>>();
            saw_hidden_weekend |= !hidden_labels.is_empty();
            saw_hidden_missing |= !hidden_cells.is_empty();

            let baseline = native_output(&frame, &body, false, false, frame.generation, style);
            let failed = native_output(&frame, &body, true, true, frame.generation, style);
            let composed = native_output(&frame, &body, true, false, frame.generation, style);
            assert_eq!(failed.1, baseline.1);
            assert_eq!(failed.2, baseline.2);
            if !composed.0 {
                let boundaries = cells
                    .iter()
                    .filter(|native_cell| {
                        let top = native_cell.base_y * cell.1 + native_cell.y_offset_px;
                        top == clip_bottom || top + metrics.side_px == clip_top
                    })
                    .count();
                if boundaries > 0 {
                    assert_eq!(composed.1, baseline.1);
                    assert!(
                        baseline
                            .1
                            .iter()
                            .any(|output| *output != pixel(style.bg, style.back))
                    );
                    checked_boundary_output += boundaries;
                }
                continue;
            }

            let stride = i32::from(width) * cell.0;
            let check_fallback = |x: i32, y: i32, fallback_width: i32| {
                let top = y * cell.1;
                for column in 0..fallback_width {
                    let left = (x + column) * cell.0;
                    let indexes = (top..top + cell.1)
                        .flat_map(|py| {
                            (left..left + cell.0).map(move |px| (py * stride + px) as usize)
                        })
                        .collect::<Vec<_>>();
                    assert!(
                        indexes.iter().any(|index| baseline.2[*index] & 255 != 0),
                        "empty fallback character at ({}, {y}): {}",
                        x + column,
                        (0..width)
                            .map(|column| body[(column, y as u16)].symbol())
                            .collect::<String>()
                    );
                    assert!(indexes.iter().all(|index| composed.2[*index] == 0));
                    assert!(
                        indexes
                            .iter()
                            .any(|index| composed.1[*index] != baseline.1[*index])
                    );
                }
            };
            for label in &hidden_labels {
                check_fallback(clip.x, label.fallback_y, 3);
            }
            for native_cell in &hidden_cells {
                check_fallback(native_cell.fallback_x, native_cell.fallback_y, 1);
            }

            let output_in_rect = |left: i32, top: i32, right: i32, bottom: i32| {
                (top.max(clip_top)..bottom.min(clip_bottom)).any(|y| {
                    (left.max(0)..right.min(stride)).any(|x| {
                        let index = (y * stride + x) as usize;
                        composed.1[index] != baseline.1[index]
                    })
                })
            };
            for native_cell in cells {
                let left = native_cell.base_x * cell.0 + native_cell.x_offset_px;
                let top = native_cell.base_y * cell.1 + native_cell.y_offset_px;
                let right = left + metrics.side_px;
                let bottom = top + metrics.side_px;
                let fallback_visible = native_cell.fallback_y >= clip.y
                    && native_cell.fallback_y < clip.y + clip.height;
                let fallback_has_ink = fallback_visible
                    && (native_cell.fallback_y * cell.1..(native_cell.fallback_y + 1) * cell.1)
                        .any(|y| {
                            (native_cell.fallback_x * cell.0..(native_cell.fallback_x + 1) * cell.0)
                                .any(|x| baseline.2[(y * stride + x) as usize] & 255 != 0)
                        });
                if visible(top, bottom) && !fully_visible(top, bottom) {
                    assert!(output_in_rect(left, top, right, bottom));
                    checked_partial_output += 1;
                }
                if fallback_visible && (top == clip_bottom || bottom == clip_top) {
                    let fallback = (native_cell.fallback_y * cell.1
                        ..(native_cell.fallback_y + 1) * cell.1)
                        .flat_map(|y| {
                            (native_cell.fallback_x * cell.0..(native_cell.fallback_x + 1) * cell.0)
                                .map(move |x| (y * stride + x) as usize)
                        })
                        .collect::<Vec<_>>();
                    if fallback
                        .iter()
                        .any(|index| baseline.1[*index] != pixel(style.bg, style.back))
                    {
                        assert!(
                            fallback
                                .iter()
                                .any(|index| composed.1[*index] != baseline.1[*index])
                        );
                        checked_boundary_output += 1;
                    }
                }
                if fallback_has_ink && !visible(top, bottom) {
                    check_fallback(native_cell.fallback_x, native_cell.fallback_y, 1);
                    checked_invisible_output += 1;
                }
            }
            for label in labels {
                let top = label.base_y * cell.1
                    + label.y_offset_px
                    + (metrics.side_px - metrics.pitch_px) / 2;
                let bottom = top + metrics.pitch_px;
                let fallback_text = (label.fallback_y >= clip.y
                    && label.fallback_y < clip.y + clip.height)
                    .then(|| {
                        (0..3)
                            .map(|offset| {
                                body[((clip.x + offset) as u16, label.fallback_y as u16)].symbol()
                            })
                            .collect::<String>()
                    });
                if fallback_text.as_deref() == Some(label.text)
                    && (top == clip_bottom || bottom == clip_top)
                {
                    check_fallback(clip.x, label.fallback_y, 3);
                    checked_boundary_output += 1;
                }
            }

            if let Some(hidden_base) = hidden_labels
                .iter()
                .map(|label| label.base_y)
                .chain(hidden_cells.iter().map(|native_cell| native_cell.base_y))
                .min()
            {
                let next_cell = cells
                    .iter()
                    .filter(|native_cell| {
                        let top = native_cell.base_y * cell.1 + native_cell.y_offset_px;
                        native_cell.base_y > hidden_base
                            && native_cell.state != NativeActivityState::Missing
                            && fully_visible(top, top + metrics.side_px)
                    })
                    .min_by_key(|native_cell| (native_cell.base_y, native_cell.y_offset_px));
                if let Some(next_cell) = next_cell {
                    let left = next_cell.base_x * cell.0 + next_cell.x_offset_px;
                    let top = next_cell.base_y * cell.1 + next_cell.y_offset_px;
                    assert!(output_in_rect(
                        left,
                        top,
                        left + metrics.side_px,
                        top + metrics.side_px
                    ));
                    for (offset, expected) in [(-3, " to "), (-2, "year"), (-1, "month")] {
                        let row = next_cell.base_y + offset;
                        assert!(row >= clip.y && row < clip.y + clip.height);
                        let line = (0..width)
                            .map(|x| body[(x, row as u16)].symbol())
                            .collect::<String>();
                        match expected {
                            " to " => assert!(
                                line.contains(" to ")
                                    && line.chars().any(|value| value.is_ascii_digit())
                            ),
                            "year" => assert!(line.split_whitespace().any(|value| {
                                value.len() == 4
                                    && value.chars().all(|digit| digit.is_ascii_digit())
                            })),
                            "month" => assert!(
                                [
                                    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep",
                                    "Oct", "Nov", "Dec"
                                ]
                                .iter()
                                .any(|month| line.contains(month))
                            ),
                            _ => unreachable!(),
                        }
                        let start = row as usize * cell.1 as usize * stride as usize;
                        let end = start + cell.1 as usize * stride as usize;
                        assert!(
                            composed.1[start..end] == baseline.1[start..end],
                            "native output changed next chunk {expected} row {row} (mask pixels {}, output pixels {}): {line}",
                            composed.2[start..end]
                                .iter()
                                .zip(&baseline.2[start..end])
                                .filter(|(left, right)| left != right)
                                .count(),
                            composed.1[start..end]
                                .iter()
                                .zip(&baseline.1[start..end])
                                .filter(|(left, right)| left != right)
                                .count()
                        );
                    }
                    checked_next_chunk_output += 1;
                }
            }

            let plan = native_plan(
                &frame,
                (stride, i32::from(height) * cell.1),
                0,
                style.fg,
                255,
            );
            let chunk_rows = cells
                .iter()
                .map(|native_cell| native_cell.base_y)
                .collect::<Vec<_>>();
            assert!(chunk_rows.iter().min() != chunk_rows.iter().max());
            assert!(
                plan.shapes
                    .iter()
                    .any(|shape| matches!(shape, text::Shape::Rect { .. }))
            );
            for row in 0..height {
                let line = (0..width)
                    .map(|x| body[(x, row)].symbol())
                    .collect::<String>();
                if line.contains("Local token activity") || line.contains(" to ") {
                    let start = row as usize * cell.1 as usize * stride as usize;
                    let end = start + cell.1 as usize * stride as usize;
                    assert_eq!(&composed.1[start..end], &baseline.1[start..end]);
                }
            }
        }

        saw_scrolls.sort_unstable();
        saw_scrolls.dedup();
        assert!(saw_scrolls.len() > 2);
        assert!(saw_hidden_weekend);
        assert!(saw_hidden_missing);
        assert!(checked_partial_output > 0);
        assert!(checked_boundary_output > 0);
        assert!(checked_invisible_output > 0);
        assert!(checked_next_chunk_output > 0);
    }

    #[test]
    fn fresh_clear_does_not_require_a_backdrop_reset() {
        use std::cell::RefCell;

        let calls = RefCell::new(Vec::new());
        let mut may_have_glass = false;
        let clear = backdrop_result_for_hwnd(
            BackgroundEffect::Clear,
            Some(GLASS_MINIMUM_BUILD),
            Some(true),
            &mut may_have_glass,
            |value| {
                calls.borrow_mut().push(value);
                -2_147_024_809
            },
        );

        assert_eq!(clear.effective, Some(BackgroundEffect::Clear));
        assert!(calls.borrow().is_empty());
        assert_eq!(clear.message, "Clear active");
        assert!(!may_have_glass);
    }

    #[test]
    fn live_glass_falls_back_to_clear_when_transparency_is_disabled() {
        use std::cell::RefCell;

        let calls = RefCell::new(Vec::new());
        let mut may_have_glass = false;
        let glass = backdrop_result_for_hwnd(
            BackgroundEffect::Glass,
            Some(GLASS_MINIMUM_BUILD),
            Some(true),
            &mut may_have_glass,
            |value| {
                calls.borrow_mut().push(value);
                0
            },
        );
        assert_eq!(glass.effective, Some(BackgroundEffect::Glass));
        assert!(may_have_glass);

        let disabled = backdrop_result_for_hwnd(
            BackgroundEffect::Glass,
            Some(GLASS_MINIMUM_BUILD),
            Some(false),
            &mut may_have_glass,
            |value| {
                calls.borrow_mut().push(value);
                0
            },
        );

        assert_eq!(disabled.effective, Some(BackgroundEffect::Clear));
        assert!(!may_have_glass);
        assert!(
            disabled
                .message
                .contains("Transparency effects are disabled")
        );
        assert_eq!(*calls.borrow(), [DWMSBT_TRANSIENTWINDOW, DWMSBT_NONE]);
    }

    #[test]
    fn rejected_initial_glass_does_not_need_a_reset_or_close() {
        let mut active = false;
        let failed = backdrop_result_for_hwnd(
            BackgroundEffect::Glass,
            Some(GLASS_MINIMUM_BUILD),
            Some(true),
            &mut active,
            |value| {
                assert_eq!(value, DWMSBT_TRANSIENTWINDOW);
                -2_147_024_809
            },
        );
        assert_eq!(failed.effective, Some(BackgroundEffect::Clear));
        assert!(failed.message.contains("0x80070057"));
        assert!(!active);
    }

    #[test]
    fn failed_glass_reset_keeps_the_hwnd_marked_until_clear_recovers() {
        use std::cell::RefCell;

        let calls = RefCell::new(Vec::new());
        let mut may_have_glass = false;
        let accepted = backdrop_result_for_hwnd(
            BackgroundEffect::Glass,
            Some(GLASS_MINIMUM_BUILD),
            Some(true),
            &mut may_have_glass,
            |_| 0,
        );
        assert_eq!(accepted.effective, Some(BackgroundEffect::Glass));
        let failed = backdrop_result_for_hwnd(
            BackgroundEffect::Glass,
            Some(GLASS_MINIMUM_BUILD),
            Some(true),
            &mut may_have_glass,
            |value| {
                calls.borrow_mut().push(value);
                -2_147_024_809
            },
        );
        assert_eq!(failed.effective, None);
        assert!(may_have_glass);
        assert!(failed.message.contains("Clear reset failed"));

        let recovered = backdrop_result_for_hwnd(
            BackgroundEffect::Clear,
            Some(GLASS_MINIMUM_BUILD),
            Some(true),
            &mut may_have_glass,
            |value| {
                calls.borrow_mut().push(value);
                0
            },
        );

        assert_eq!(recovered.effective, Some(BackgroundEffect::Clear));
        assert!(!may_have_glass);
        assert_eq!(
            *calls.borrow(),
            [
                DWMSBT_TRANSIENTWINDOW,
                DWMSBT_NONE,
                DWMSBT_NONE,
                DWMSBT_NONE
            ]
        );
    }

    #[test]
    fn stacked_half_blocks_keep_both_ink_colours_at_zero_background() {
        let mut mask = Dib::new(8, 16).unwrap();
        mask.pixels().fill(0);
        assert!(cell_shape(
            mask.dc,
            RECT {
                left: 0,
                top: 0,
                right: 8,
                bottom: 16
            },
            "▄"
        ));
        let lower = [123, 177, 255];
        let upper = [188, 155, 255];
        for (i, &coverage) in mask.pixels().iter().enumerate() {
            let colour = if i < 64 { upper } else { lower };
            for alpha in [51, 128, 255] {
                assert_eq!(
                    stacked_pixel(coverage, lower, upper, alpha),
                    pixel(colour, alpha)
                );
            }
        }
    }

    #[test]
    fn backdrop_success_failure_unsupported_and_reset_are_observable() {
        use std::cell::RefCell;

        let calls = RefCell::new(Vec::new());
        let set = |value| {
            calls.borrow_mut().push(value);
            0
        };
        let glass = backdrop_result(
            BackgroundEffect::Glass,
            Some(GLASS_MINIMUM_BUILD),
            Some(true),
            set,
        );
        assert_eq!(glass.effective, Some(BackgroundEffect::Glass));
        assert_eq!(*calls.borrow(), [DWMSBT_TRANSIENTWINDOW]);
        assert!(glass.message.contains("preview"));
        assert!(glass.message.contains("unverified"));

        let glass_again = backdrop_result(
            BackgroundEffect::Glass,
            Some(GLASS_MINIMUM_BUILD),
            Some(true),
            set,
        );
        let clear_after_glass = backdrop_result(
            BackgroundEffect::Clear,
            Some(GLASS_MINIMUM_BUILD),
            Some(true),
            set,
        );
        assert_eq!(glass_again.effective, Some(BackgroundEffect::Glass));
        assert_eq!(clear_after_glass.effective, Some(BackgroundEffect::Clear));
        assert_eq!(
            *calls.borrow(),
            [DWMSBT_TRANSIENTWINDOW, DWMSBT_TRANSIENTWINDOW, DWMSBT_NONE]
        );

        calls.borrow_mut().clear();
        let rejected = backdrop_result(
            BackgroundEffect::Glass,
            Some(GLASS_MINIMUM_BUILD),
            Some(true),
            |value| {
                calls.borrow_mut().push(value);
                if value == DWMSBT_TRANSIENTWINDOW {
                    -2_147_024_809
                } else {
                    0
                }
            },
        );
        assert_eq!(rejected.effective, Some(BackgroundEffect::Clear));
        assert_eq!(*calls.borrow(), [DWMSBT_TRANSIENTWINDOW, DWMSBT_NONE]);
        assert!(rejected.message.contains("0x80070057"));

        calls.borrow_mut().clear();
        let unsupported = backdrop_result(
            BackgroundEffect::Glass,
            Some(GLASS_MINIMUM_BUILD - 1),
            Some(true),
            set,
        );
        assert_eq!(unsupported.effective, Some(BackgroundEffect::Clear));
        assert!(calls.borrow().is_empty());
        assert!(unsupported.message.contains("22620"));

        calls.borrow_mut().clear();
        let effects_off = backdrop_result(
            BackgroundEffect::Glass,
            Some(GLASS_MINIMUM_BUILD),
            Some(false),
            set,
        );
        assert_eq!(effects_off.effective, Some(BackgroundEffect::Clear));
        assert_eq!(*calls.borrow(), [DWMSBT_NONE]);
        assert!(
            effects_off
                .message
                .contains("Transparency effects are disabled")
        );

        calls.borrow_mut().clear();
        let clear = backdrop_result(BackgroundEffect::Clear, None, None, set);
        assert_eq!(clear.effective, Some(BackgroundEffect::Clear));
        assert_eq!(*calls.borrow(), [DWMSBT_NONE]);

        let clear_reset_failed =
            backdrop_result(BackgroundEffect::Clear, None, None, |_| -2_147_024_809);
        assert_eq!(clear_reset_failed.effective, None);
        assert!(clear_reset_failed.message.contains("0x80070057"));
        assert!(clear_reset_failed.message.contains("retry failed"));

        calls.borrow_mut().clear();
        let rejected_and_not_reset = backdrop_result(
            BackgroundEffect::Glass,
            Some(GLASS_MINIMUM_BUILD),
            Some(true),
            |value| {
                calls.borrow_mut().push(value);
                -2_147_024_809
            },
        );
        assert_eq!(rejected_and_not_reset.effective, None);
        assert_eq!(
            *calls.borrow(),
            [DWMSBT_TRANSIENTWINDOW, DWMSBT_NONE, DWMSBT_NONE]
        );
        assert!(!rejected_and_not_reset.message.contains("Clear active"));
        assert!(
            rejected_and_not_reset
                .message
                .contains("Clear reset failed")
        );

        assert_eq!(
            api_unavailable(BackgroundEffect::Glass).effective,
            Some(BackgroundEffect::Clear)
        );
        assert!(
            api_unavailable(BackgroundEffect::Glass)
                .message
                .contains("unavailable")
        );
        assert_eq!(
            api_unavailable(BackgroundEffect::Clear).effective,
            Some(BackgroundEffect::Clear)
        );
        assert!(
            api_unavailable(BackgroundEffect::Clear)
                .message
                .contains("Clear active")
        );
    }

    #[test]
    fn transparency_registry_values_are_interpreted_as_windows_settings() {
        assert_eq!(transparency_effects(Some(0)), Some(false));
        assert_eq!(transparency_effects(Some(1)), Some(true));
        assert_eq!(transparency_effects(None), None);
    }

    #[test]
    fn disabled_transparency_falls_back_to_clear_even_when_windows_accepts_attributes() {
        use std::cell::RefCell;

        let calls = RefCell::new(Vec::new());
        let glass = backdrop_result(
            BackgroundEffect::Glass,
            Some(GLASS_MINIMUM_BUILD),
            Some(false),
            |value| {
                calls.borrow_mut().push(value);
                0
            },
        );

        assert_eq!(glass.effective, Some(BackgroundEffect::Clear));
        assert_eq!(*calls.borrow(), [DWMSBT_NONE]);
        assert!(glass.message.contains("Transparency effects are disabled"));
        assert!(glass.message.contains("Glass not applied"));
    }

    #[test]
    fn missing_transparency_setting_falls_back_to_clear_with_diagnosis() {
        use std::cell::RefCell;

        let calls = RefCell::new(Vec::new());
        let glass = backdrop_result(
            BackgroundEffect::Glass,
            Some(GLASS_MINIMUM_BUILD),
            None,
            |value| {
                calls.borrow_mut().push(value);
                0
            },
        );

        assert_eq!(glass.effective, Some(BackgroundEffect::Clear));
        assert_eq!(*calls.borrow(), [DWMSBT_NONE]);
        assert!(
            glass
                .message
                .contains("Transparency effects setting is unavailable")
        );
        assert!(glass.message.contains("Glass not applied"));
    }

    #[test]
    fn fresh_clear_on_unsupported_windows_does_not_call_backdrop_attribute() {
        use std::cell::RefCell;

        let calls = RefCell::new(Vec::new());
        let clear = backdrop_result(
            BackgroundEffect::Clear,
            Some(GLASS_MINIMUM_BUILD - 1),
            Some(true),
            |value| {
                calls.borrow_mut().push(value);
                -2_147_024_809
            },
        );

        assert_eq!(clear.effective, Some(BackgroundEffect::Clear));
        assert!(calls.borrow().is_empty());
        assert!(clear.message.contains("Clear active"));
    }

    #[test]
    fn clear_reset_retries_once_after_a_failure() {
        use std::cell::Cell;

        let attempts = Cell::new(0);
        let clear = backdrop_result(
            BackgroundEffect::Clear,
            Some(GLASS_MINIMUM_BUILD),
            Some(true),
            |_| {
                let attempt = attempts.get();
                attempts.set(attempt + 1);
                if attempt == 0 { -2_147_024_809 } else { 0 }
            },
        );

        assert_eq!(attempts.get(), 2);
        assert_eq!(clear.effective, Some(BackgroundEffect::Clear));
        assert!(clear.message.contains("retry succeeded"));
    }

    #[test]
    fn accepted_glass_remains_active_for_layered_preview() {
        use std::cell::RefCell;

        let calls = RefCell::new(Vec::new());
        let status = backdrop_result(
            BackgroundEffect::Glass,
            Some(GLASS_MINIMUM_BUILD),
            Some(true),
            |value| {
                calls.borrow_mut().push(value);
                0
            },
        );

        assert_eq!(status.effective, Some(BackgroundEffect::Glass));
        assert_eq!(*calls.borrow(), [DWMSBT_TRANSIENTWINDOW]);
        assert!(status.message.contains("preview"));
        assert!(status.message.contains("unverified"));
    }

    #[test]
    fn explicit_clear_after_glass_reports_recovery_when_reset_fails() {
        use std::cell::RefCell;

        let calls = RefCell::new(Vec::new());
        let glass = backdrop_result(
            BackgroundEffect::Glass,
            Some(GLASS_MINIMUM_BUILD),
            Some(true),
            |value| {
                calls.borrow_mut().push(value);
                0
            },
        );
        assert_eq!(glass.effective, Some(BackgroundEffect::Glass));
        assert_eq!(*calls.borrow(), [DWMSBT_TRANSIENTWINDOW]);

        let clear = backdrop_result(
            BackgroundEffect::Clear,
            Some(GLASS_MINIMUM_BUILD),
            Some(true),
            |value| {
                calls.borrow_mut().push(value);
                -2_147_024_809
            },
        );

        assert_eq!(clear.effective, None);
        assert_eq!(
            *calls.borrow(),
            [DWMSBT_TRANSIENTWINDOW, DWMSBT_NONE, DWMSBT_NONE]
        );
        assert!(clear.message.contains("retry failed"));
        assert!(!clear.message.contains("Clear active"));
    }

    #[test]
    fn unavailable_dwm_api_on_a_fresh_clear_window_reports_clear_active() {
        let status = api_unavailable(BackgroundEffect::Clear);

        assert_eq!(status.effective, Some(BackgroundEffect::Clear));
        assert!(status.message.contains("Clear active"));
        assert!(status.message.contains("DWM background API is unavailable"));
    }

    #[test]
    fn failed_clear_reset_can_recover_on_a_later_attempt() {
        use std::cell::Cell;

        let attempts = Cell::new(0);
        let failed = backdrop_result(
            BackgroundEffect::Clear,
            Some(GLASS_MINIMUM_BUILD),
            Some(true),
            |_| {
                attempts.set(attempts.get() + 1);
                -2_147_024_809
            },
        );
        assert_eq!(failed.effective, None);
        assert_eq!(attempts.get(), 2);
        assert!(failed.message.contains("retry failed"));

        let recovered = backdrop_result(
            BackgroundEffect::Clear,
            Some(GLASS_MINIMUM_BUILD),
            Some(true),
            |_| 0,
        );
        assert_eq!(recovered.effective, Some(BackgroundEffect::Clear));
        assert_eq!(recovered.message, "Clear active");
    }

    #[test]
    fn current_user_registry_handle_is_sign_extended_on_x64() {
        if size_of::<usize>() == 8 {
            assert_eq!(
                current_user_key() as isize,
                (0x8000_0001u32 as i32) as isize
            );
        }
    }

    #[test]
    fn missing_transparency_value_under_valid_hkcu_is_not_an_invalid_handle() {
        const ERROR_FILE_NOT_FOUND: i32 = 2;
        const ERROR_INVALID_HANDLE: i32 = 6;
        let sub_key = "Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize";
        let missing_name = "TokTockMissingTransparencyTest_6df674e9";

        let (missing_result, missing_value) =
            transparency_registry_read_at(current_user_key(), sub_key, missing_name);
        assert_eq!(missing_result, ERROR_FILE_NOT_FOUND);
        assert_eq!(missing_value, None);

        let (invalid_result, invalid_value) =
            transparency_registry_read_at(usize::MAX as *mut c_void, sub_key, missing_name);
        assert_eq!(invalid_result, ERROR_INVALID_HANDLE);
        assert_eq!(invalid_value, None);
    }

    #[test]
    fn supported_windows_registry_query_allows_a_missing_live_value() {
        const ERROR_INVALID_HANDLE: i32 = 6;
        let (result, value) = transparency_registry_read();

        assert_ne!(result, ERROR_INVALID_HANDLE, "HKCU must be sign-extended");
        assert_eq!(value.is_some(), result == 0);
    }
}
