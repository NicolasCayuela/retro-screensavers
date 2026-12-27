//! Small drawing surface for the settings window: smooth rounded shapes and
//! pictures drawn in software, text drawn by Windows.

use windows::core::{w, Result, HSTRING};
use windows::Win32::Foundation::{COLORREF, RECT, SIZE};
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::UI::WindowsAndMessaging::{DrawIconEx, DI_NORMAL, HICON};

/// Rectangle in layout units (1/96 inch).
#[derive(Clone, Copy)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

#[derive(Clone, Copy)]
pub enum Font {
    Body,
    Strong,
    Title,
    Small,
}

#[derive(Clone, Copy)]
pub enum Align {
    Left,
    Center,
    Right,
}

pub struct Canvas {
    pub w: i32,
    pub h: i32,
    /// Device pixels per layout unit.
    pub scale: f32,
    dc: HDC,
    bitmap: HBITMAP,
    bits: *mut u32,
    fonts: [HFONT; 4],
}

fn blend(under: u32, over: u32, k: f32) -> u32 {
    let k = (k.clamp(0.0, 1.0) * 256.0) as u32;
    let mix = |shift: u32| ((under >> shift & 255) * (256 - k) + (over >> shift & 255) * k) >> 8 << shift;
    mix(16) | mix(8) | mix(0)
}

impl Canvas {
    pub fn new(w: i32, h: i32, scale: f32) -> Result<Self> {
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w,
                biHeight: -h, // top-down
                biPlanes: 1,
                biBitCount: 32,
                ..Default::default()
            },
            ..Default::default()
        };
        unsafe {
            let dc = CreateCompatibleDC(None);
            let mut bits = std::ptr::null_mut();
            let bitmap = CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut bits, None, 0)?;
            SelectObject(dc, bitmap);
            SetBkMode(dc, TRANSPARENT);
            let font = |size: f32, weight: i32| {
                CreateFontW(
                    -(size * scale).round() as i32, 0, 0, 0, weight, 0, 0, 0, 0, 0, 0, CLEARTYPE_QUALITY.0 as u32, 0,
                    w!("Segoe UI"),
                )
            };
            let fonts = [font(13.0, 400), font(13.0, 600), font(21.0, 600), font(12.0, 600)];
            Ok(Canvas { w, h, scale, dc, bitmap, bits: bits as *mut u32, fonts })
        }
    }

    /// Layout units to device pixels.
    pub fn scaled(&self, r: Rect) -> Rect {
        let f = |v: i32| (v as f32 * self.scale).round() as i32;
        Rect { x: f(r.x), y: f(r.y), w: f(r.x + r.w) - f(r.x), h: f(r.y + r.h) - f(r.y) }
    }

    fn pixels(&mut self) -> &mut [u32] {
        // The bitmap is w * h pixels and lives as long as the window.
        unsafe {
            let _ = GdiFlush();
            std::slice::from_raw_parts_mut(self.bits, (self.w * self.h) as usize)
        }
    }

    pub fn clear(&mut self, color: u32) {
        self.pixels().fill(color);
    }

    /// Paints a rounded rectangle; `color` gets the offset inside it.
    fn shape(&mut self, r: Rect, radius: i32, color: impl Fn(i32, i32) -> u32) {
        let s = self.scaled(r);
        let radius = (radius as f32 * self.scale).min(s.w.min(s.h) as f32 / 2.0);
        let (w, h) = (self.w, self.h);
        let px = self.pixels();
        // Only the corners need the slow way.
        let round = radius.ceil() as i32;
        for y in s.y.max(0)..(s.y + s.h).min(h) {
            let straight = (s.y + round..s.y + s.h - round).contains(&y);
            for x in s.x.max(0)..(s.x + s.w).min(w) {
                let p = &mut px[(y * w + x) as usize];
                if straight || (s.x + round..s.x + s.w - round).contains(&x) {
                    *p = color(x - s.x, y - s.y);
                    continue;
                }
                // Distance outside the rounded corner gives smooth edges.
                let out = |v: i32, size: i32| {
                    let v = v as f32 + 0.5;
                    (radius - v).max(v - (size as f32 - radius)).max(0.0)
                };
                let cover = radius + 0.5 - out(x - s.x, s.w).hypot(out(y - s.y, s.h));
                if cover > 0.0 {
                    *p = blend(*p, color(x - s.x, y - s.y), cover);
                }
            }
        }
    }

    pub fn fill(&mut self, r: Rect, radius: i32, color: u32) {
        self.shape(r, radius, |_, _| color);
    }

    /// Stretches a `w` by `h` picture over `r`.
    pub fn image(&mut self, r: Rect, picture: &[u32], w: usize, h: usize, radius: i32) {
        let s = self.scaled(r);
        self.shape(r, radius, |x, y| {
            picture[y as usize * h / s.h as usize * w + x as usize * w / s.w as usize]
        });
    }

    pub fn text(&mut self, r: Rect, text: &str, font: Font, color: u32, align: Align) {
        let s = self.scaled(r);
        let mut r = RECT { left: s.x, top: s.y, right: s.x + s.w, bottom: s.y + s.h };
        let align = match align {
            Align::Left => DT_LEFT,
            Align::Center => DT_CENTER,
            Align::Right => DT_RIGHT,
        };
        let mut text: Vec<u16> = HSTRING::from(text).as_wide().to_vec();
        if text.is_empty() {
            return;
        }
        unsafe {
            SelectObject(self.dc, self.fonts[font as usize]);
            SetTextColor(self.dc, COLORREF((color & 255) << 16 | color & 0xFF00 | color >> 16));
            DrawTextW(self.dc, &mut text, &mut r, align | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX | DT_END_ELLIPSIS);
        }
    }

    /// Text moved to the left by `offset`, and cut off at the edges of `r`.
    pub fn text_from(&mut self, r: Rect, text: &str, font: Font, color: u32, offset: i32) {
        let s = self.scaled(r);
        unsafe {
            IntersectClipRect(self.dc, s.x, s.y, s.x + s.w, s.y + s.h);
        }
        let wide = Rect { x: r.x - offset, w: r.w + offset + 20_000, ..r };
        self.text(wide, text, font, color, Align::Left);
        unsafe {
            SelectClipRgn(self.dc, None);
        }
    }

    pub fn icon(&mut self, r: Rect, icon: HICON) {
        let s = self.scaled(r);
        let _ = unsafe { DrawIconEx(self.dc, s.x, s.y, icon, s.w, s.h, 0, None, DI_NORMAL) };
    }

    /// Thin diagonal cross in the middle of `r`.
    pub fn cross(&mut self, r: Rect, size: i32, color: u32) {
        let s = self.scaled(r);
        let half = size as f32 * self.scale / 2.0;
        let (cx, cy) = (s.x as f32 + s.w as f32 / 2.0, s.y as f32 + s.h as f32 / 2.0);
        let w = self.w;
        let pixels = self.pixels();
        for y in (cy - half) as i32..=(cy + half) as i32 {
            for x in (cx - half) as i32..=(cx + half) as i32 {
                let (dx, dy) = (x as f32 + 0.5 - cx, y as f32 + 0.5 - cy);
                let far = (dx - dy).abs().min((dx + dy).abs()) * std::f32::consts::FRAC_1_SQRT_2;
                let a = (1.1 - far).clamp(0.0, 1.0);
                let out = &mut pixels[(y * w + x) as usize];
                let mix = |shift: u32| {
                    let [from, to] = [*out, color].map(|c| (c >> shift & 255) as f32);
                    ((from + (to - from) * a) as u32) << shift
                };
                *out = mix(16) | mix(8) | mix(0);
            }
        }
    }

    /// Width of a text in layout units.
    pub fn text_width(&self, text: &str, font: Font) -> i32 {
        let text: Vec<u16> = text.encode_utf16().collect();
        let mut size = SIZE::default();
        unsafe {
            SelectObject(self.dc, self.fonts[font as usize]);
            let _ = GetTextExtentPoint32W(self.dc, &text, &mut size);
        }
        (size.cx as f32 / self.scale).ceil() as i32
    }

    pub fn show(&self, target: HDC) {
        let _ = unsafe { BitBlt(target, 0, 0, self.w, self.h, self.dc, 0, 0, SRCCOPY) };
    }
}

impl Drop for Canvas {
    fn drop(&mut self) {
        unsafe {
            let _ = DeleteDC(self.dc);
            let _ = DeleteObject(self.bitmap);
            for font in self.fonts {
                let _ = DeleteObject(font);
            }
        }
    }
}
