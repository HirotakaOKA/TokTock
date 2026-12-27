use windows_numerics::Vector2;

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

#[derive(Clone, Debug, PartialEq)]
pub(super) enum Shape {
    Line {
        clip: [f32; 4],
        from: [f32; 2],
        to: [f32; 2],
        color: [f32; 4],
        width: f32,
        dashed: bool,
    },
    Rect {
        clip: [f32; 4],
        rect: [f32; 4],
        color: [f32; 4],
        width: f32,
        fill: bool,
    },
    Text {
        clip: [f32; 4],
        rect: [f32; 4],
        color: [f32; 4],
        text: String,
    },
}

pub(super) struct Text {
    target: ID2D1DCRenderTarget,
    brush: ID2D1SolidColorBrush,
    formats: [IDWriteTextFormat; 2],
    activity_format: IDWriteTextFormat,
    dashed: ID2D1StrokeStyle,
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
            let font_size = points as f32 * dpi as f32 / 72.0;
            let format = |weight, size| -> windows::core::Result<IDWriteTextFormat> {
                let format = write.CreateTextFormat(
                    family,
                    None,
                    weight,
                    DWRITE_FONT_STYLE_NORMAL,
                    DWRITE_FONT_STRETCH_NORMAL,
                    size,
                    w!("ja-JP"),
                )?;
                format.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER)?;
                format.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP)?;
                Ok(format)
            };
            let formats = [
                format(DWRITE_FONT_WEIGHT_NORMAL, font_size)?,
                format(DWRITE_FONT_WEIGHT_BOLD, font_size)?,
            ];
            // Keep three-letter weekday labels inside their narrow native pitch.
            let activity_format = format(DWRITE_FONT_WEIGHT_NORMAL, font_size * 0.75)?;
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
            let dashed = factory.CreateStrokeStyle(
                &D2D1_STROKE_STYLE_PROPERTIES {
                    startCap: D2D1_CAP_STYLE_FLAT,
                    endCap: D2D1_CAP_STYLE_FLAT,
                    dashCap: D2D1_CAP_STYLE_FLAT,
                    lineJoin: D2D1_LINE_JOIN_MITER,
                    miterLimit: 1.0,
                    dashStyle: D2D1_DASH_STYLE_DASH,
                    dashOffset: 0.0,
                },
                None,
            )?;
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
                activity_format,
                dashed,
                cascadia: exists.as_bool(),
            })
        }
    }

    pub fn draw_native(
        &self,
        dc: HDC,
        bounds: RECT,
        shapes: &[Shape],
        fail_after_first: bool,
    ) -> windows::core::Result<bool> {
        unsafe {
            let bounds = windows::Win32::Foundation::RECT {
                left: bounds.left,
                top: bounds.top,
                right: bounds.right,
                bottom: bounds.bottom,
            };
            self.target.BindDC(dc, &bounds)?;
            self.target.BeginDraw();
            self.target.Clear(Some(&D2D1_COLOR_F::default()));
            self.target
                .SetAntialiasMode(D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
            let mut injected = false;
            for (index, shape) in shapes.iter().enumerate() {
                let (clip, color) = match shape {
                    Shape::Line { clip, color, .. }
                    | Shape::Rect { clip, color, .. }
                    | Shape::Text { clip, color, .. } => (clip, color),
                };
                let clip = D2D_RECT_F {
                    left: clip[0],
                    top: clip[1],
                    right: clip[2],
                    bottom: clip[3],
                };
                self.target
                    .PushAxisAlignedClip(&clip, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
                self.brush.SetColor(&D2D1_COLOR_F {
                    r: color[0],
                    g: color[1],
                    b: color[2],
                    a: color[3],
                });
                match shape {
                    Shape::Line {
                        from,
                        to,
                        width,
                        dashed,
                        ..
                    } => self.target.DrawLine(
                        Vector2::new(from[0], from[1]),
                        Vector2::new(to[0], to[1]),
                        &self.brush,
                        *width,
                        dashed.then_some(&self.dashed),
                    ),
                    Shape::Rect {
                        rect, width, fill, ..
                    } => {
                        let rect = D2D_RECT_F {
                            left: rect[0],
                            top: rect[1],
                            right: rect[2],
                            bottom: rect[3],
                        };
                        if *fill {
                            self.target.FillRectangle(&rect, &self.brush);
                        } else {
                            self.target.DrawRectangle(&rect, &self.brush, *width, None);
                        }
                    }
                    Shape::Text { rect, text, .. } => {
                        let rect = D2D_RECT_F {
                            left: rect[0],
                            top: rect[1],
                            right: rect[2],
                            bottom: rect[3],
                        };
                        let text = text.encode_utf16().collect::<Vec<_>>();
                        self.target.DrawText(
                            &text,
                            &self.activity_format,
                            &rect,
                            &self.brush,
                            D2D1_DRAW_TEXT_OPTIONS_CLIP,
                            DWRITE_MEASURING_MODE_NATURAL,
                        );
                    }
                }
                self.target.PopAxisAlignedClip();
                if fail_after_first && index == 0 {
                    injected = true;
                    break;
                }
            }
            self.target.EndDraw(None, None)?;
            Ok(!injected)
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
            self.brush.SetColor(&D2D1_COLOR_F {
                r: 1.0,
                g: 1.0,
                b: 1.0,
                a: 1.0,
            });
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
