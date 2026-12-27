//! Text from Windows fonts, as pixels or as outlines.

use std::ffi::c_void;

use windows::core::HSTRING;
use windows::Win32::Foundation::{COLORREF, POINT, SIZE};
use windows::Win32::Graphics::Gdi::*;

/// Memory drawing context with a font selected.
struct Dc {
    dc: HDC,
    font: HFONT,
}

impl Dc {
    fn new(face: &str, height: i32, weight: i32) -> Self {
        unsafe {
            let dc = CreateCompatibleDC(None);
            let font = CreateFontW(
                -height, 0, 0, 0, weight, 0, 0, 0, 0, 0, 0, ANTIALIASED_QUALITY.0 as u32, 0, &HSTRING::from(face),
            );
            SelectObject(dc, font);
            Dc { dc, font }
        }
    }
}

impl Drop for Dc {
    fn drop(&mut self) {
        unsafe {
            let _ = DeleteDC(self.dc);
            let _ = DeleteObject(self.font);
        }
    }
}

/// Coverage values 0..=255.
pub struct Label {
    pub w: usize,
    pub h: usize,
    pub cover: Vec<u8>,
}

/// One line of text, drawn piece by piece since it can be very long.
pub struct Line {
    dc: Dc,
    text: Vec<u16>,
    pad: i32,
    pub w: usize,
    pub h: usize,
}

impl Line {
    /// Letters are about `height` pixels high.
    pub fn new(text: &str, face: &str, height: usize, weight: i32) -> Self {
        let text: Vec<u16> = text.encode_utf16().collect();
        let dc = Dc::new(face, height as i32, weight);
        let mut size = SIZE::default();
        unsafe {
            let _ = GetTextExtentPoint32W(dc.dc, &text, &mut size);
        }
        // Room for letters that lean out of their box.
        let pad = height as i32 / 8 + 1;
        Line { dc, text, pad, w: (size.cx + 2 * pad) as usize, h: size.cy as usize }
    }

    /// At most `w` columns from column `left` on.
    pub fn piece(&self, left: usize, w: usize) -> Label {
        let (w, h) = (w.min(self.w.saturating_sub(left)), self.h);
        let empty = Label { w: 0, h: 0, cover: Vec::new() };
        if w * h == 0 {
            return empty;
        }
        let dc = self.dc.dc;
        unsafe {
            let info = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: w as i32,
                    biHeight: -(h as i32), // top-down
                    biPlanes: 1,
                    biBitCount: 32,
                    ..Default::default()
                },
                ..Default::default()
            };
            let mut bits: *mut c_void = std::ptr::null_mut();
            let Ok(bitmap) = CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut bits, None, 0) else { return empty };
            let old = SelectObject(dc, bitmap);
            SetBkMode(dc, TRANSPARENT);
            SetTextColor(dc, COLORREF(0xFFFFFF));
            let _ = TextOutW(dc, self.pad - left as i32, 0, &self.text);
            let _ = GdiFlush();
            // The bitmap holds w * h pixels until it is deleted below.
            let cover = std::slice::from_raw_parts(bits as *const u32, w * h).iter().map(|p| (p >> 8) as u8).collect();
            SelectObject(dc, old);
            let _ = DeleteObject(bitmap);
            Label { w, h, cover }
        }
    }
}

/// Draws a whole `text`.
pub fn label(text: &str, face: &str, height: usize, weight: i32) -> Label {
    let line = Line::new(text, face, height, weight);
    if text.is_empty() { Label { w: 0, h: 0, cover: Vec::new() } } else { line.piece(0, line.w) }
}

/// Closed outlines of a line of text whose letters are 1 unit high, with y
/// up. Curves become short straight pieces.
pub fn outlines(text: &str, face: &str, weight: i32) -> Vec<Vec<[f32; 2]>> {
    const EM: i32 = 1024;
    let dc = Dc::new(face, EM, weight);
    let units: Vec<u16> = text.encode_utf16().collect();
    let (mut points, mut kinds) = (Vec::new(), Vec::new());
    unsafe {
        // The box around the letters is not part of the shape.
        SetBkMode(dc.dc, TRANSPARENT);
        let _ = BeginPath(dc.dc);
        let _ = TextOutW(dc.dc, 0, 0, &units);
        let _ = EndPath(dc.dc);
        let n = GetPath(dc.dc, None, None, 0).max(0);
        points.resize(n as usize, POINT::default());
        kinds.resize(n as usize, 0u8);
        if n == 0 || GetPath(dc.dc, Some(points.as_mut_ptr()), Some(kinds.as_mut_ptr()), n) != n {
            return Vec::new();
        }
    }
    let at = |p: &POINT| [p.x as f32 / EM as f32, -p.y as f32 / EM as f32];
    let mut out: Vec<Vec<[f32; 2]>> = Vec::new();
    let mut i = 0;
    while i < points.len() {
        let kind = kinds[i] as u32 & !PT_CLOSEFIGURE;
        if kind == PT_MOVETO || out.is_empty() {
            out.push(vec![at(&points[i])]);
            i += 1;
        } else if kind == PT_BEZIERTO && i + 2 < points.len() {
            let line = out.last_mut().unwrap();
            let (a, b, c, d) = (line[line.len() - 1], at(&points[i]), at(&points[i + 1]), at(&points[i + 2]));
            for step in 1..=4 {
                let t = step as f32 / 4.0;
                let u = 1.0 - t;
                let k = [u * u * u, 3.0 * u * u * t, 3.0 * u * t * t, t * t * t];
                line.push(std::array::from_fn(|n| k[0] * a[n] + k[1] * b[n] + k[2] * c[n] + k[3] * d[n]));
            }
            i += 3;
        } else {
            out.last_mut().unwrap().push(at(&points[i]));
            i += 1;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pieces_make_up_the_line() {
        let line = Line::new("Some words, long enough", "Arial", 40, 400);
        let whole = line.piece(0, line.w);
        let parts: Vec<Label> = (0..line.w).step_by(64).map(|x| line.piece(x, 64)).collect();
        assert!(whole.cover.iter().any(|&c| c > 200));
        for y in 0..line.h {
            let row: Vec<u8> = parts.iter().flat_map(|p| p.cover[y * p.w..(y + 1) * p.w].to_vec()).collect();
            assert_eq!(row, whole.cover[y * whole.w..(y + 1) * whole.w]);
        }
    }

    #[test]
    fn shapes_of_many_scripts() {
        // Latin, Arabic, Chinese and a symbol outside the first plane.
        for text in ["OpenGL", "\u{633}\u{644}\u{627}\u{645}", "\u{4e2d}", "\u{1f600}"] {
            let shapes = outlines(text, "Tahoma", 700);
            assert!(shapes.iter().any(|s| s.len() > 3), "{text}");
        }
    }
}
