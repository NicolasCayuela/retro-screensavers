//! Starfield and Flying Windows: things that come towards the viewer.
//! Speeds were measured on recordings of the originals.

use crate::draw::Canvas;
use crate::rng::Rng;
use crate::settings::Settings;
use crate::{Area, Effect};

/// Share of the depth travelled per second at normal speed.
const STAR_SPEED: f32 = 0.27;
const WINDOW_SPEED: f32 = 0.17;
/// Nearest depth, where 1 is the farthest.
const NEAR: f32 = 0.03;

const COLORS: [u32; 16] = [
    0xFFFFFF, 0xFFFFFF, 0xFFFFFF, 0xC0C0C0, 0xC0C0C0, 0x808080, 0xA0C0FF, 0xFF2010, 0xFF2010, 0x800000, 0x10E020,
    0x008000, 0x000090, 0x800080, 0x008080, 0x808000,
];

struct Body {
    /// Position on the farthest plane, where the screen is -1..1.
    at: [f32; 2],
    z: f32,
    color: u32,
}

impl Body {
    fn new(z: f32, spread: f32, rng: &mut Rng) -> Self {
        let at = [0; 2].map(|_| (rng.unit() * 2.0 - 1.0) * spread);
        Body { at, z, color: COLORS[rng.below(COLORS.len())] }
    }
}

pub struct Stars {
    canvas: Canvas,
    bodies: Vec<Body>,
    speed: f32,
    windows: bool,
}

impl Stars {
    pub fn starfield(w: usize, h: usize, s: &Settings, rng: &mut Rng) -> Self {
        Self::new(w, h, s.int("starfield_count"), STAR_SPEED * s.factor("starfield_speed"), false, rng)
    }

    pub fn windows(w: usize, h: usize, s: &Settings, rng: &mut Rng) -> Self {
        Self::new(w, h, s.int("flywin_count"), WINDOW_SPEED * s.factor("flywin_speed"), true, rng)
    }

    fn new(w: usize, h: usize, count: i32, speed: f32, windows: bool, rng: &mut Rng) -> Self {
        let bodies = (0..count)
            .map(|_| {
                let z = NEAR + (1.0 - NEAR) * rng.unit();
                // Spread evenly over the screen at the start.
                let mut b = Body::new(z, 1.0, rng);
                b.at = b.at.map(|v| v * z);
                b
            })
            .collect();
        let mut stars = Stars { canvas: Canvas::new(w, h, 0), bodies, speed, windows };
        if windows {
            // They bunch up differently once they have travelled a while.
            (0..100).for_each(|_| stars.travel(0.1 * WINDOW_SPEED / speed, rng));
        }
        stars.render();
        stars
    }

    fn travel(&mut self, dt: f32, rng: &mut Rng) {
        for b in &mut self.bodies {
            b.z -= self.speed * dt;
            // Windows start closer together, so that more of them get near.
            let (margin, spread) = if self.windows { (1.1, 0.6) } else { (1.0, 1.0) };
            if b.z < NEAR || b.at.iter().any(|v| v.abs() > b.z * margin) {
                *b = Body::new(1.0, spread, rng);
            }
        }
    }

    fn render(&mut self) {
        let c = &mut self.canvas;
        c.begin();
        let (hw, hh) = (c.w as f32 / 2.0, c.h as f32 / 2.0);
        for b in &self.bodies {
            let (x, y) = (hw + hw * b.at[0] / b.z, hh + hh * b.at[1] / b.z);
            // Distant ones are dimmer.
            let light = (1.4 - b.z).clamp(0.4, 1.0);
            if self.windows {
                window(c, x, y, (hh * 0.014 * b.z.powf(-1.6)).min(hh * 0.19), b.color);
            } else {
                let size = (hh / 480.0 * 0.9 / b.z).clamp(1.0, (hh / 90.0).max(1.0)).round();
                c.rect(x, y, x + size, y + size, dim(0xFFFFFF, light));
            }
        }
        c.end();
    }
}

fn dim(color: u32, k: f32) -> u32 {
    let k = (k * 256.0) as u32;
    (((color & 0xFF00FF) * k >> 8) & 0xFF00FF) | (((color & 0x00FF00) * k >> 8) & 0x00FF00)
}

/// A window with a cross and a dotted trail, `size` high.
fn window(c: &mut Canvas, x: f32, y: f32, size: f32, color: u32) {
    let size = size.round().max(1.0);
    let (left, top) = ((x - size / 2.0).round(), (y - size / 2.0).round());
    if size < 4.0 {
        c.rect(left, top, left + size, top + size, color);
        return;
    }
    let bar = (size / 9.0).round().max(1.0);
    for k in [0.0, 0.5, 1.0] {
        let at = ((size - bar) * k).round();
        c.rect(left + at, top, left + at + bar, top + size, color);
        c.rect(left, top + at, left + size, top + at + bar, color);
    }
    let gap = (size / 9.0).round().max(1.0) * 2.0;
    for column in 1..=3 {
        let mut y = top + if column % 2 == 0 { gap / 2.0 } else { 0.0 };
        while y < top + size {
            let x = left - gap * column as f32;
            let dot = if column == 1 { bar } else { 1.0 };
            c.rect(x, y, x + dot, y + dot, color);
            y += gap;
        }
    }
}

impl Effect for Stars {
    fn update(&mut self, dt: f64, rng: &mut Rng) -> bool {
        self.travel(dt as f32, rng);
        self.render();
        true
    }

    fn pixels(&self) -> &[u32] {
        &self.canvas.color
    }

    fn dirty(&self) -> Option<&[Area]> {
        Some(&self.canvas.dirty)
    }
}
