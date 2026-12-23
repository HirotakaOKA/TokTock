use windows::{
    Win32::Graphics::{
        Direct2D::{
            Common::{D2D_RECT_F, D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_COLOR_F},
            *,
        },
        DirectWrite::*,
        Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM,
        Gdi::HDC,
    },
    core::{BOOL, w},
};
use windows_sys::Win32::Foundation::RECT;

pub(super) struct Text {
    target: ID2D1DCRenderTarget,
    brush: ID2D1SolidColorBrush,
    formats: [IDWriteTextFormat; 2],
    pub cascadia: bool,
}

impl Text {
    pub fn new(points: i32, dpi: u32) -> windows::core::Result<Self> {
        unsafe {
            let write: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
            let mut fonts = None;
            write.GetSystemFontCollection(&mut fonts, false)?;
            let fonts = fonts.unwrap();
            let mut family = w!("Consolas");
            let mut index = 0;
            let mut exists = BOOL(0);
            fonts.FindFamilyName(w!("Cascadia Mono"), &mut index, &mut exists)?;
            if exists.as_bool() {
                family = w!("Cascadia Mono");
            }
            let format = |weight| -> windows::core::Result<IDWriteTextFormat> {
                let format = write.CreateTextFormat(
                    family,
                    None,
                    weight,
                    DWRITE_FONT_STYLE_NORMAL,
                    DWRITE_FONT_STRETCH_NORMAL,
                    points as f32 * dpi as f32 / 72.0,
                    w!("ja-JP"),
                )?;
                format.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER)?;
                format.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP)?;
                Ok(format)
            };
            let formats = [
                format(DWRITE_FONT_WEIGHT_NORMAL)?,
                format(DWRITE_FONT_WEIGHT_BOLD)?,
            ];
            let factory: ID2D1Factory = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
            let props = D2D1_RENDER_TARGET_PROPERTIES {
                // The mask is composed by GDI. Use the software target to avoid driver paths.
                r#type: D2D1_RENDER_TARGET_TYPE_SOFTWARE,
                pixelFormat: Common::D2D1_PIXEL_FORMAT {
                    format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
                },
                dpiX: 96.0,
                dpiY: 96.0,
                ..Default::default()
            };
            let target = factory.CreateDCRenderTarget(&props)?;
            target.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
            let brush = target.CreateSolidColorBrush(
                &D2D1_COLOR_F {
                    r: 1.0,
                    g: 1.0,
                    b: 1.0,
                    a: 1.0,
                },
                None,
            )?;
            Ok(Self {
                target,
                brush,
                formats,
                cascadia: exists.as_bool(),
            })
        }
    }

    // Physical pixels are DIPs at 96 DPI; font size is converted once in new().
    pub fn draw(
        &self,
        dc: HDC,
        bounds: RECT,
        runs: &[(RECT, Vec<u16>, bool)],
    ) -> windows::core::Result<()> {
        unsafe {
            let rect = windows::Win32::Foundation::RECT {
                left: bounds.left,
                top: bounds.top,
                right: bounds.right,
                bottom: bounds.bottom,
            };
            self.target.BindDC(dc, &rect)?;
            self.target.BeginDraw();
            self.target.Clear(Some(&D2D1_COLOR_F::default()));
            for (rect, text, bold) in runs {
                let rect = D2D_RECT_F {
                    left: rect.left as f32,
                    top: rect.top as f32,
                    right: rect.right as f32,
                    bottom: rect.bottom as f32,
                };
                self.target.DrawText(
                    text,
                    &self.formats[usize::from(*bold)],
                    &rect,
                    &self.brush,
                    D2D1_DRAW_TEXT_OPTIONS_CLIP,
                    DWRITE_MEASURING_MODE_NATURAL,
                );
            }
            self.target.EndDraw(None, None)
        }
    }
}
