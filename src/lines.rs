//! Mystify and Beziers: shapes whose corners bounce around, followed by a
//! trail of earlier positions. Speeds were measured on recordings.

use std::collections::VecDeque;

use crate::draw::{hue, Canvas};
use crate::raster::pack;
use crate::rng::Rng;
use crate::settings::Settings;
use crate::{Area, Effect};

const CURVE_STEPS: usize = 24;

struct Point {
    pos: [f32; 2],
    vel: [f32; 2],
}

struct Shape {
    points: Vec<Point>,
    /// Time and positions, newest first.
    trail: VecDeque<(f64, Vec<[f32; 2]>)>,
    from: [f32; 3],
    to: [f32; 3],
    /// Progress from one colour to the other.
    fade: f32,
}

pub struct Lines {
    canvas: Canvas,
    shapes: Vec<Shape>,
    style: Style,
    speed: f32,
    /// `f64`, since it runs for days.
    time: f64,
    hue: f32,
}

/// Screen widths (or heights) per second, always at least half of `top`.
fn velocity(top: f32, rng: &mut Rng) -> f32 {
    top * (0.4 + 0.6 * rng.unit())
}

/// Any colour that is not too dark.
fn color(rng: &mut Rng) -> [f32; 3] {
    let c = [0; 3].map(|_| rng.unit());
    let top = c.iter().fold(0.01f32, |a, &b| a.max(b));
    c.map(|v| v / top * top.max(0.55))
}

/// How a set of shapes looks and moves.
struct Style {
    corners: usize,
    lines: usize,
    /// Seconds between two lines of a trail at normal speed.
    gap: f32,
    /// Fastest corner, in screen widths or heights per second.
    top: f32,
    curves: bool,
    /// Seconds for one turn of the colour wheel; 0 fades between random
    /// colours instead.
    wheel: f32,
}

impl Lines {
    pub fn mystify(w: usize, h: usize, s: &Settings, rng: &mut Rng) -> Self {
        let lines = s.int("mystify_lines") as usize;
        let style = Style { corners: 4, lines, gap: 0.035, top: 0.24, curves: false, wheel: 0.0 };
        Self::new([w, h], s.int("mystify_shapes"), style, s.factor("mystify_speed"), rng)
    }

    pub fn beziers(w: usize, h: usize, s: &Settings, rng: &mut Rng) -> Self {
        let style = if s.int("beziers_style") == 0 {
            Style { corners: 8, lines: 30, gap: 0.017, top: 0.3, curves: true, wheel: 300.0 }
        } else {
            Style { corners: 14, lines: 9, gap: 0.056, top: 0.13, curves: true, wheel: 40.0 }
        };
        Self::new([w, h], s.int("beziers_shapes"), style, s.factor("beziers_speed"), rng)
    }

    fn new([w, h]: [usize; 2], shapes: i32, style: Style, speed: f32, rng: &mut Rng) -> Self {
        let mut effect = Lines { canvas: Canvas::new(w, h, 0), shapes: Vec::new(), style, speed, time: 0.0, hue: 0.0 };
        for _ in 0..shapes {
            let points = (0..effect.style.corners)
                .map(|_| {
                    let sign = |rng: &mut Rng| if rng.below(2) == 0 { 1.0 } else { -1.0 };
                    let vel = [0; 2].map(|_| velocity(effect.style.top, rng) * sign(rng));
                    Point { pos: [w as f32 * rng.unit(), h as f32 * rng.unit()], vel }
                })
                .collect();
            effect.shapes.push(Shape { points, trail: VecDeque::new(), from: color(rng), to: color(rng), fade: 0.0 });
        }
        effect.update(0.0, rng);
        effect
    }

    fn draw(&mut self) {
        self.canvas.begin();
        let gap = self.style.gap / self.speed;
        for (i, shape) in self.shapes.iter().enumerate() {
            let rgb = if self.style.wheel > 0.0 {
                pack(hue(self.hue + i as f32 / self.shapes.len() as f32, 0.8))
            } else {
                pack(std::array::from_fn(|k| shape.from[k] + (shape.to[k] - shape.from[k]) * shape.fade))
            };
            let mut next = 0;
            for (time, points) in &shape.trail {
                if (self.time - time) as f32 + 1e-4 < next as f32 * gap {
                    continue;
                }
                next += 1;
                if self.style.curves {
                    curve(&mut self.canvas, points, rgb);
                } else {
                    for k in 0..points.len() {
                        self.canvas.line(points[k], points[(k + 1) % points.len()], rgb);
                    }
                }
                if next >= self.style.lines {
                    break;
                }
            }
        }
        self.canvas.end();
    }
}

/// Closed smooth curve: each pair of points holds the handles of one piece,
/// and pieces join halfway between neighbouring handles.
fn curve(canvas: &mut Canvas, p: &[[f32; 2]], color: u32) {
    let n = p.len();
    let mid = |a: [f32; 2], b: [f32; 2]| [(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0];
    for i in (0..n).step_by(2) {
        let (h0, h1) = (p[i], p[i + 1]);
        let (a, b) = (mid(p[(i + n - 1) % n], h0), mid(h1, p[(i + 2) % n]));
        let mut last = a;
        for s in 1..=CURVE_STEPS {
            let t = s as f32 / CURVE_STEPS as f32;
            let u = 1.0 - t;
            let k = [u * u * u, 3.0 * u * u * t, 3.0 * u * t * t, t * t * t];
            let at = std::array::from_fn(|c| k[0] * a[c] + k[1] * h0[c] + k[2] * h1[c] + k[3] * b[c]);
            canvas.line(last, at, color);
            last = at;
        }
    }
}

impl Effect for Lines {
    fn update(&mut self, dt: f64, rng: &mut Rng) -> bool {
        self.time += dt;
        let dt = dt as f32;
        let (size, top) = ([self.canvas.w as f32, self.canvas.h as f32], self.style.top);
        if self.style.wheel > 0.0 {
            self.hue = (self.hue + dt * self.speed / self.style.wheel).fract();
        }
        let keep = self.style.lines as f32 * self.style.gap / self.speed + 0.1;
        for shape in &mut self.shapes {
            shape.fade += dt * self.speed / 4.0;
            if shape.fade >= 1.0 {
                shape.fade = 0.0;
                shape.from = shape.to;
                shape.to = color(rng);
            }
            for p in &mut shape.points {
                for k in 0..2 {
                    p.pos[k] += p.vel[k] * size[k] * self.speed * dt;
                    if p.pos[k] < 0.0 || p.pos[k] > size[k] {
                        p.pos[k] = p.pos[k].clamp(0.0, size[k]);
                        p.vel[k] = velocity(top, rng) * if p.pos[k] > 0.0 { -1.0 } else { 1.0 };
                    }
                }
            }
            shape.trail.push_front((self.time, shape.points.iter().map(|p| p.pos).collect()));
            while shape.trail.back().is_some_and(|t| (self.time - t.0) as f32 > keep) {
                shape.trail.pop_back();
            }
        }
        self.draw();
        true
    }

    fn pixels(&self) -> &[u32] {
        &self.canvas.color
    }

    fn dirty(&self) -> Option<&[Area]> {
        Some(&self.canvas.dirty)
    }
}
