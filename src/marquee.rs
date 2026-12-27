//! Marquee: a line of text that crosses the screen from right to left.
//! Speed and colours were measured on a recording.

use std::collections::VecDeque;

use crate::draw::Canvas;
use crate::glyphs::{Label, Line};
use crate::rng::Rng;
use crate::settings::Settings;
use crate::{Area, Effect};

/// Screen widths per second.
const SPEED: f32 = 0.185;
/// Columns per piece of the text.
const PIECE: usize = 1024;

pub struct Marquee {
    canvas: Canvas,
    line: Line,
    /// Pieces in view, from piece number `first` on.
    pieces: VecDeque<Label>,
    first: usize,
    /// Text colour for each coverage value.
    shades: Vec<u32>,
    x: f32,
    y: usize,
    speed: f32,
    random: bool,
}

impl Marquee {
    pub fn new(w: usize, h: usize, s: &Settings, rng: &mut Rng) -> Self {
        let (text, back) = match s.int("marquee_color") {
            0 => (0xFF00FF, 0x000080),
            1 => (0x20FF40, 0x000000),
            _ => (0xFFFFFF, 0x000000),
        };
        let mix = |k: u32, shift: u32| ((text >> shift & 255) * k + (back >> shift & 255) * (255 - k)) / 255 << shift;
        let height = ((h as f32 * s.factor("marquee_size")) as usize).max(6);
        let mut marquee = Marquee {
            canvas: Canvas::new(w, h, back),
            line: Line::new(&s.words("marquee_text"), "Times New Roman", height, 400),
            pieces: VecDeque::new(),
            first: 0,
            shades: (0..256).map(|k| mix(k, 16) | mix(k, 8) | mix(k, 0)).collect(),
            x: w as f32,
            y: 0,
            speed: SPEED * w as f32 * s.factor("marquee_speed"),
            random: s.int("marquee_place") == 1,
        };
        marquee.start(rng);
        marquee.render();
        marquee
    }

    fn start(&mut self, rng: &mut Rng) {
        let room = self.canvas.h.saturating_sub(self.line.h);
        self.pieces.clear();
        self.first = 0;
        self.x = self.canvas.w as f32;
        self.y = if self.random { rng.below(room + 1) } else { room / 2 };
    }

    fn render(&mut self) {
        let (c, line) = (&mut self.canvas, &self.line);
        c.begin();
        let left = self.x.round() as i32;
        let from = (-left).max(0) as usize;
        let to = (c.w as i32 - left).clamp(0, line.w as i32) as usize;
        if from < to {
            while self.first < from / PIECE {
                self.pieces.pop_front();
                self.first += 1;
            }
            while (self.first + self.pieces.len()) * PIECE < to {
                self.pieces.push_back(line.piece((self.first + self.pieces.len()) * PIECE, PIECE));
            }
            for (i, piece) in self.pieces.iter().enumerate() {
                let start = (self.first + i) * PIECE;
                let (from, to) = (from.max(start), to.min(start + piece.w));
                if from >= to {
                    continue;
                }
                for row in 0..piece.h.min(c.h - self.y) {
                    let at = (self.y + row) * c.w + (left + from as i32) as usize;
                    let cover = &piece.cover[row * piece.w..][from - start..to - start];
                    for (pixel, &k) in c.color[at..].iter_mut().zip(cover) {
                        *pixel = self.shades[k as usize];
                    }
                }
            }
            c.touch(left as f32, self.y as f32, (left + to as i32 - 1) as f32, (self.y + line.h - 1) as f32);
        }
        c.end();
    }
}

impl Effect for Marquee {
    fn update(&mut self, dt: f64, rng: &mut Rng) -> bool {
        let before = self.x.round();
        self.x -= self.speed * dt as f32;
        if self.x < -(self.line.w as f32) {
            self.start(rng);
        }
        let moved = self.x.round() != before;
        if moved {
            self.render();
        }
        moved
    }

    fn pixels(&self) -> &[u32] {
        &self.canvas.color
    }

    fn dirty(&self) -> Option<&[Area]> {
        Some(&self.canvas.dirty)
    }
}
