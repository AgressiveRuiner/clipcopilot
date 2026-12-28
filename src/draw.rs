//! Рисование: Direct2D и DirectWrite. Все размеры в независимых от DPI единицах (1/96 дюйма).

use std::collections::HashMap;

use windows::{
    Win32::{
        Foundation::HWND,
        Graphics::{
            Direct2D::{
                Common::{D2D_RECT_F, D2D_SIZE_U, D2D1_ALPHA_MODE_IGNORE, D2D1_COLOR_F, D2D1_PIXEL_FORMAT},
                D2D1_ANTIALIAS_MODE_ALIASED, D2D1_BITMAP_INTERPOLATION_MODE_LINEAR, D2D1_BITMAP_PROPERTIES,
                D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT, D2D1_FACTORY_TYPE_SINGLE_THREADED,
                D2D1_HWND_RENDER_TARGET_PROPERTIES, D2D1_RENDER_TARGET_PROPERTIES, D2D1_ROUNDED_RECT,
                D2D1CreateFactory, ID2D1Bitmap, ID2D1Factory, ID2D1HwndRenderTarget, ID2D1SolidColorBrush,
            },
            DirectWrite::{
                DWRITE_FACTORY_TYPE_SHARED, DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_WEIGHT,
                DWRITE_LINE_SPACING_METHOD_UNIFORM, DWRITE_PARAGRAPH_ALIGNMENT_CENTER, DWRITE_TEXT_ALIGNMENT_CENTER,
                DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_TEXT_METRICS, DWRITE_TRIMMING,
                DWRITE_TRIMMING_GRANULARITY_CHARACTER, DWRITE_WORD_WRAPPING_NO_WRAP, DWRITE_WORD_WRAPPING_WRAP,
                DWriteCreateFactory, IDWriteFactory, IDWriteTextFormat, IDWriteTextLayout,
            },
            Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM,
        },
    },
    core::{BOOL, HSTRING, Result, w},
};
use windows_numerics::Vector2;

use crate::clipboard::Thumbnail;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Rect {
    pub fn new(x: f32, y: f32, w: f32, h: f32) -> Self {
        Self { x, y, w, h }
    }

    pub fn contains(&self, x: f32, y: f32) -> bool {
        (self.x..self.x + self.w).contains(&x) && (self.y..self.y + self.h).contains(&y)
    }

    pub fn inset(&self, by: f32) -> Self {
        Self::new(self.x + by, self.y + by, self.w - 2.0 * by, self.h - 2.0 * by)
    }

    fn d2d(&self) -> D2D_RECT_F {
        D2D_RECT_F { left: self.x, top: self.y, right: self.x + self.w, bottom: self.y + self.h }
    }
}

/// Цвет 0xRRGGBB.
pub type Color = u32;

fn color(rgb: Color) -> D2D1_COLOR_F {
    let part = |shift: u32| ((rgb >> shift) & 0xFF) as f32 / 255.0;
    D2D1_COLOR_F { r: part(16), g: part(8), b: part(0), a: 1.0 }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Font {
    Body,
    Small,
    Icon,
}

pub const LINE: f32 = 19.0;

pub struct Painter {
    d2d: ID2D1Factory,
    dwrite: IDWriteFactory,
    body: IDWriteTextFormat,
    small: IDWriteTextFormat,
    icon: IDWriteTextFormat,
    surface: Option<Surface>,
}

struct Surface {
    target: ID2D1HwndRenderTarget,
    brush: ID2D1SolidColorBrush,
    bitmaps: HashMap<u64, ID2D1Bitmap>,
}

impl Painter {
    pub fn new() -> Result<Self> {
        unsafe {
            let d2d: ID2D1Factory = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
            let dwrite: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
            let mut fonts = None;
            dwrite.GetSystemFontCollection(&mut fonts, false)?;
            // Windows 11 и Windows 10 рисуют значки разными шрифтами с одинаковыми кодами.
            let icons = w!("Segoe Fluent Icons");
            let (mut index, mut found) = (0, BOOL(0));
            if let Some(fonts) = &fonts {
                fonts.FindFamilyName(icons, &mut index, &mut found)?;
            }
            let icons = if found.as_bool() { icons } else { w!("Segoe MDL2 Assets") };
            let format = |family, size| {
                dwrite.CreateTextFormat(
                    family,
                    None,
                    DWRITE_FONT_WEIGHT(400),
                    DWRITE_FONT_STYLE_NORMAL,
                    DWRITE_FONT_STRETCH_NORMAL,
                    size,
                    w!("ru-RU"),
                )
            };
            let body = format(w!("Segoe UI"), 14.0)?;
            // Одинаковая высота строк, даже если в тексте есть эмодзи или иероглифы.
            body.SetLineSpacing(DWRITE_LINE_SPACING_METHOD_UNIFORM, LINE, 15.0)?;
            let small = format(w!("Segoe UI"), 12.0)?;
            let icon = format(icons, 14.0)?;
            for format in [&body, &small] {
                let sign = dwrite.CreateEllipsisTrimmingSign(format)?;
                let trimming =
                    DWRITE_TRIMMING { granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER, ..Default::default() };
                format.SetTrimming(&trimming, &sign)?;
            }
            Ok(Self { d2d, dwrite, body, small, icon, surface: None })
        }
    }

    fn layout(&self, text: &str, font: Font, width: f32, height: f32) -> Result<IDWriteTextLayout> {
        let format = match font {
            Font::Body => &self.body,
            Font::Small => &self.small,
            Font::Icon => &self.icon,
        };
        unsafe { self.dwrite.CreateTextLayout(&HSTRING::from(text), format, width.max(1.0), height) }
    }

    /// Высота текста с переносами, но не больше `max_lines` строк.
    pub fn text_height(&self, text: &str, width: f32, max_lines: usize) -> f32 {
        let mut metrics = DWRITE_TEXT_METRICS::default();
        let measured = self
            .layout(text, Font::Body, width, 10_000.0)
            .and_then(|layout| unsafe { layout.GetMetrics(&mut metrics) });
        let lines = if measured.is_ok() { metrics.lineCount.clamp(1, max_lines as u32) } else { 1 };
        lines as f32 * LINE
    }

    /// Забывает поверхность: окно изменило размер или DPI.
    pub fn reset(&mut self) {
        self.surface = None;
    }

    pub fn paint(&mut self, window: HWND, size: (u32, u32), dpi: u32, draw: impl FnOnce(&mut Frame)) -> Result<()> {
        let mut surface = match self.surface.take() {
            Some(surface) => surface,
            None => unsafe {
                let target = self.d2d.CreateHwndRenderTarget(
                    &D2D1_RENDER_TARGET_PROPERTIES { dpiX: dpi as f32, dpiY: dpi as f32, ..Default::default() },
                    &D2D1_HWND_RENDER_TARGET_PROPERTIES {
                        hwnd: window,
                        pixelSize: D2D_SIZE_U { width: size.0, height: size.1 },
                        ..Default::default()
                    },
                )?;
                let brush = target.CreateSolidColorBrush(&color(0), None)?;
                Surface { target, brush, bitmaps: HashMap::new() }
            },
        };
        unsafe { surface.target.BeginDraw() };
        draw(&mut Frame { painter: self, surface: &mut surface });
        // При ошибке поверхность не возвращается на место и в следующий раз создаётся заново.
        unsafe { surface.target.EndDraw(None, None)? };
        self.surface = Some(surface);
        Ok(())
    }
}

pub struct Frame<'a> {
    painter: &'a Painter,
    surface: &'a mut Surface,
}

impl Frame<'_> {
    fn brush(&self, rgb: Color) -> &ID2D1SolidColorBrush {
        unsafe { self.surface.brush.SetColor(&color(rgb)) };
        &self.surface.brush
    }

    pub fn clear(&self, rgb: Color) {
        unsafe { self.surface.target.Clear(Some(&color(rgb))) };
    }

    pub fn fill(&self, rect: Rect, radius: f32, rgb: Color) {
        let shape = D2D1_ROUNDED_RECT { rect: rect.d2d(), radiusX: radius, radiusY: radius };
        unsafe { self.surface.target.FillRoundedRectangle(&shape, self.brush(rgb)) };
    }

    pub fn outline(&self, rect: Rect, radius: f32, width: f32, rgb: Color) {
        let shape = D2D1_ROUNDED_RECT { rect: rect.inset(width / 2.0).d2d(), radiusX: radius, radiusY: radius };
        unsafe { self.surface.target.DrawRoundedRectangle(&shape, self.brush(rgb), width, None) };
    }

    pub fn clip(&mut self, rect: Rect, draw: impl FnOnce(&mut Self)) {
        unsafe { self.surface.target.PushAxisAlignedClip(&rect.d2d(), D2D1_ANTIALIAS_MODE_ALIASED) };
        draw(self);
        unsafe { self.surface.target.PopAxisAlignedClip() };
    }

    /// Текст с переносами, лишнее обрезается многоточием.
    pub fn text(&self, text: &str, rect: Rect, rgb: Color) {
        self.write(text, Font::Body, rect, rgb, true, false);
    }

    /// Одна строка, выровненная по высоте.
    pub fn line(&self, text: &str, font: Font, rect: Rect, rgb: Color) {
        self.write(text, font, rect, rgb, false, false);
    }

    pub fn centered(&self, text: &str, font: Font, rect: Rect, rgb: Color) {
        self.write(text, font, rect, rgb, false, true);
    }

    /// Ширина строки.
    pub fn width(&self, text: &str, font: Font) -> f32 {
        let mut metrics = DWRITE_TEXT_METRICS::default();
        let _ = self.painter.layout(text, font, 10_000.0, 100.0).and_then(|l| unsafe { l.GetMetrics(&mut metrics) });
        metrics.widthIncludingTrailingWhitespace
    }

    fn write(&self, text: &str, font: Font, rect: Rect, rgb: Color, wrap: bool, center: bool) {
        let Ok(layout) = self.painter.layout(text, font, rect.w, rect.h) else { return };
        unsafe {
            let _ = layout.SetWordWrapping(if wrap { DWRITE_WORD_WRAPPING_WRAP } else { DWRITE_WORD_WRAPPING_NO_WRAP });
            let _ = layout.SetTextAlignment(if center {
                DWRITE_TEXT_ALIGNMENT_CENTER
            } else {
                DWRITE_TEXT_ALIGNMENT_LEADING
            });
            if !wrap {
                let _ = layout.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
            }
            self.surface.target.PushAxisAlignedClip(&rect.d2d(), D2D1_ANTIALIAS_MODE_ALIASED);
            self.surface.target.DrawTextLayout(
                Vector2 { x: rect.x, y: rect.y },
                &layout,
                self.brush(rgb),
                D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT,
            );
            self.surface.target.PopAxisAlignedClip();
        }
    }

    pub fn image(&mut self, id: u64, image: &Thumbnail, rect: Rect) {
        let target = &self.surface.target;
        let bitmap = self.surface.bitmaps.entry(id).or_insert_with_key(|_| unsafe {
            target
                .CreateBitmap(
                    D2D_SIZE_U { width: image.width, height: image.height },
                    Some(image.pixels.as_ptr().cast()),
                    image.width * 4,
                    &D2D1_BITMAP_PROPERTIES {
                        pixelFormat: D2D1_PIXEL_FORMAT {
                            format: DXGI_FORMAT_B8G8R8A8_UNORM,
                            alphaMode: D2D1_ALPHA_MODE_IGNORE,
                        },
                        dpiX: 96.0,
                        dpiY: 96.0,
                    },
                )
                .expect("размер миниатюры меньше предела Direct2D")
        });
        unsafe {
            target.DrawBitmap(&*bitmap, Some(&rect.d2d()), 1.0, D2D1_BITMAP_INTERPOLATION_MODE_LINEAR, None);
        }
    }
}
