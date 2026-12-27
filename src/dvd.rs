//! Bouncing logo of an idle DVD player: it moves diagonally at a steady pace
//! and takes another colour at every edge. The logo is our own drawing.

use crate::draw::Canvas;
use crate::glyphs;
use crate::rng::Rng;
use crate::settings::Settings;
use crate::{Area, Effect};

const COLORS: [u32; 8] = [0xFFFFFF, 0x00FEFF, 0xFF8300, 0x0026FF, 0xFFFA01, 0xFF2600, 0xFF008B, 0x25FF01];

pub struct Dvd {
    canvas: Canvas,
    logo: Mask,
    pos: [f32; 2],
    vel: [f32; 2],
    color: usize,
    change: bool,
}

/// Coverage values 0..=255 with an empty pixel on every side.
struct Mask {
    w: usize,
    h: usize,
    cover: Vec<u8>,
}

/// Slanted letters above a disc seen at an angle, at most `w` by `h` pixels.
fn draw_logo(text: &str, w: f32, h: f32) -> Mask {
    /// Samples per pixel along each axis.
    const FINE: usize = 4;
    const SLANT: f32 = 0.2;
    let label = glyphs::label(text, "Arial Black", ((w * 0.8) as usize).clamp(24, 400), 900);
    let inked = |x: usize, y: usize| label.cover[y * label.w + x] > 127;
    let columns: Vec<usize> = (0..label.w).filter(|&x| (0..label.h).any(|y| inked(x, y))).collect();
    let rows: Vec<usize> = (0..label.h).filter(|&y| (0..label.w).any(|x| inked(x, y))).collect();
    let ink = columns.first().zip(rows.first()).map(|(&x, &y)| {
        [x as f32, y as f32, (columns[columns.len() - 1] + 1 - x) as f32, (rows[rows.len() - 1] + 1 - y) as f32]
    });
    // Heights relative to the width.
    let letters = ink.map_or(0.0, |[_, _, iw, ih]| (1.2 * ih / iw).min(0.42));
    let (gap, disc) = (0.05, 0.2);
    let total = letters + gap + disc;
    let w = w.min(h / total).max(2.0);

    let covered = |x: f32, y: f32| {
        if y < letters {
            let Some([ix, iy, iw, ih]) = ink else { return false };
            let v = y / letters;
            let lean = SLANT * letters;
            // A short text is not pulled over the whole width.
            let across = (1.0 - lean).min(1.5 * letters * iw / ih);
            let u = (x - lean * (1.0 - v) - (1.0 - lean - across) / 2.0) / across;
            return (0.0..1.0).contains(&u) && inked((ix + u * iw) as usize, (iy + v * ih) as usize);
        }
        let (dx, dy) = ((x - 0.5) / 0.5, (y - total + disc / 2.0) / (disc / 2.0));
        let r = dx * dx + dy * dy;
        (0.045..1.0).contains(&r)
    };
    let (pw, ph) = (w as usize + 2, ((w * total) as usize).max(1) + 2);
    let mut cover = vec![0; pw * ph];
    for y in 1..ph - 1 {
        for x in 1..pw - 1 {
            let at = |v: usize, i: usize| (v as f32 - 1.0 + (i as f32 + 0.5) / FINE as f32) / w;
            let hits = (0..FINE * FINE).filter(|i| covered(at(x, i % FINE), at(y, i / FINE))).count();
            cover[y * pw + x] = (hits * 255 / (FINE * FINE)) as u8;
        }
    }
    Mask { w: pw, h: ph, cover }
}

impl Dvd {
    pub fn new(w: usize, h: usize, s: &Settings, rng: &mut Rng) -> Self {
        let logo = draw_logo(s.text("dvd_text"), w as f32 * s.factor("dvd_size"), h as f32 * 0.8);
        let speed = w as f32 * 0.165 * s.factor("dvd_speed");
        let mut dvd = Dvd {
            canvas: Canvas::new(w, h, 0),
            logo,
            pos: [0.0; 2],
            // Slightly off the diagonal, so that the path varies.
            vel: [speed, speed * 0.9].map(|v| if rng.below(2) == 0 { v } else { -v }),
            color: 0,
            change: s.on("dvd_colors"),
        };
        dvd.pos = dvd.range().map(|r| r * rng.unit());
        if dvd.change {
            dvd.color = rng.below(COLORS.len());
        }
        dvd.render();
        dvd
    }

    /// The empty border of the logo may leave the screen.
    fn range(&self) -> [f32; 2] {
        [self.canvas.w + 2 - self.logo.w, self.canvas.h + 2 - self.logo.h].map(|r| r as f32)
    }

    fn render(&mut self) {
        let (c, m) = (&mut self.canvas, &self.logo);
        c.begin();
        // Blend between pixels, or slow movement would look jerky.
        let [x, y] = self.pos.map(|v| v as usize);
        let [fx, fy] = self.pos.map(|v| (v.fract() * 256.0) as u32);
        let parts = [(256 - fx) * (256 - fy), fx * (256 - fy), (256 - fx) * fy, fx * fy];
        let color = COLORS[self.color];
        for row in 1..m.h {
            let sy = y + row - 1;
            if sy >= c.h {
                break;
            }
            let (this, above) = (&m.cover[row * m.w..][..m.w], &m.cover[(row - 1) * m.w..][..m.w]);
            let width = (m.w - 1).min(c.w - x);
            let line = &mut c.color[sy * c.w + x..][..width];
            for (i, out) in line.iter_mut().enumerate() {
                let near = [this[i + 1], this[i], above[i + 1], above[i]];
                let a = near.iter().zip(parts).map(|(&v, p)| v as u32 * p).sum::<u32>() >> 16;
                if a > 0 {
                    let channel = |shift: u32| ((color >> shift & 255) * a / 255) << shift;
                    *out = channel(16) | channel(8) | channel(0);
                }
            }
        }
        c.touch(x as f32, y as f32, (x + m.w - 2) as f32, (y + m.h - 2) as f32);
        c.end();
    }
}

impl Effect for Dvd {
    fn update(&mut self, dt: f64, rng: &mut Rng) -> bool {
        let range = self.range();
        for k in 0..2 {
            self.pos[k] += self.vel[k] * dt as f32;
            if self.pos[k] < 0.0 || self.pos[k] > range[k] {
                self.pos[k] = self.pos[k].clamp(0.0, range[k]);
                self.vel[k] = self.vel[k].abs() * if self.pos[k] > 0.0 { -1.0 } else { 1.0 };
                if self.change {
                    // Any colour but the current one.
                    self.color = (self.color + 1 + rng.below(COLORS.len() - 1)) % COLORS.len();
                }
            }
        }
        self.render();
        true
    }

    fn pixels(&self) -> &[u32] {
        &self.canvas.color
    }

    fn dirty(&self) -> Option<&[Area]> {
        Some(&self.canvas.dirty)
    }

    fn frame_secs(&self) -> f64 {
        1.0 / 120.0
    }
}
