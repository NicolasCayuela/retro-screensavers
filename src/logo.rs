//! Jumping logo: a still picture that moves to another place now and then,
//! like the default screensaver of Windows XP, or bounces off the edges.

use std::path::Path;

use crate::draw::{Canvas, Floater};
use crate::images::{self, Image};
use crate::rng::Rng;
use crate::settings::Settings;
use crate::{Area, Effect};

pub struct Logo {
    canvas: Canvas,
    image: Image,
    floater: Floater,
    bounce: bool,
    /// Seconds between jumps, and until the next one.
    every: f64,
    left: f64,
}

impl Logo {
    pub fn new(w: usize, h: usize, s: &Settings, rng: &mut Rng) -> Self {
        let size = ((h as f32 * s.factor("logo_size")) as usize).max(4);
        let max = [(size * 2).min(w), size];
        let file = s.text("logo_file");
        let own = || images::from_bytes(include_bytes!("../assets/logo.png"), max);
        let image = if file.is_empty() { own() } else { images::load(Path::new(file), max, f64::MAX).or_else(|_| own()) }
            .unwrap_or(Image { w: 1, h: 1, px: vec![0xFFFFFF] });
        let every = s.int("logo_secs") as f64;
        let mut logo = Logo {
            canvas: Canvas::new(w, h, 0),
            floater: Floater::new([(w - image.w) as f32, (h - image.h) as f32], w as f32 * 0.09, rng),
            image,
            bounce: s.int("logo_motion") == 1,
            every,
            left: every,
        };
        logo.render();
        logo
    }

    fn range(&self) -> [f32; 2] {
        [(self.canvas.w - self.image.w) as f32, (self.canvas.h - self.image.h) as f32]
    }

    fn render(&mut self) {
        let (c, i) = (&mut self.canvas, &self.image);
        c.begin();
        let [x, y] = self.floater.pos.map(|v| v as usize);
        for (row, line) in i.px.chunks(i.w).enumerate() {
            let at = (y + row) * c.w + x;
            c.color[at..at + i.w].copy_from_slice(line);
        }
        c.touch(x as f32, y as f32, (x + i.w - 1) as f32, (y + i.h - 1) as f32);
        c.end();
    }
}

impl Effect for Logo {
    fn update(&mut self, dt: f64, rng: &mut Rng) -> bool {
        let range = self.range();
        if self.bounce {
            self.floater.advance(dt as f32, range, rng);
        } else {
            self.left -= dt;
            if self.left > 0.0 {
                return false;
            }
            self.left = self.every;
            self.floater.pos = range.map(|r| r * rng.unit());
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
        // The runner caps the time it reports, so look several times.
        if self.bounce { 1.0 / 120.0 } else { self.left.clamp(0.01, 0.2) }
    }
}
