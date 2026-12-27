//! Drawing helpers shared by the simpler screensavers.

use crate::raster::{Frame, Vertex};
use crate::rng::Rng;
use crate::Area;

/// Side of a tile, in pixels.
const TILE: usize = 32;

/// Picture that remembers which tiles changed, so that little has to be
/// cleared and copied to the screen.
pub struct Canvas {
    pub w: usize,
    pub h: usize,
    pub color: Vec<u32>,
    back: u32,
    /// Tiles per row.
    across: usize,
    /// Tiles drawn on by the previous picture and by the current one.
    before: Vec<bool>,
    now: Vec<bool>,
    /// Areas that differ from the previous picture.
    pub dirty: Vec<Area>,
}

impl Canvas {
    pub fn new(w: usize, h: usize, back: u32) -> Self {
        let across = w.div_ceil(TILE);
        let tiles = vec![true; across * h.div_ceil(TILE)];
        Canvas { w, h, color: vec![back; w * h], back, across, before: tiles.clone(), now: tiles, dirty: Vec::new() }
    }

    /// Calls `f` for every horizontal run of marked tiles. Runs may bridge
    /// `gap` other tiles.
    fn runs(&self, gap: usize, marked: impl Fn(usize) -> bool, mut f: impl FnMut(Area)) {
        for first in (0..self.now.len()).step_by(self.across) {
            let mut x = 0;
            while x < self.across {
                let start = x;
                while let Some(next) = (x..self.across.min(x + gap + 1)).find(|&n| marked(first + n)) {
                    if x == start && next > start {
                        break;
                    }
                    x = next + 1;
                }
                if x > start {
                    let y = first / self.across * TILE;
                    f([start * TILE, y, (x * TILE).min(self.w), (y + TILE).min(self.h)]);
                }
                x += 1;
            }
        }
    }

    /// Wipes what the previous picture drew.
    pub fn begin(&mut self) {
        let mut color = std::mem::take(&mut self.color);
        self.runs(
            0,
            |t| self.now[t],
            |[x0, y0, x1, y1]| {
                for y in y0..y1 {
                    color[y * self.w + x0..y * self.w + x1].fill(self.back);
                }
            },
        );
        self.color = color;
        std::mem::swap(&mut self.before, &mut self.now);
        self.now.fill(false);
    }

    /// Works out the changed areas.
    pub fn end(&mut self) {
        let mut dirty = std::mem::take(&mut self.dirty);
        dirty.clear();
        // One larger copy costs less than several small ones.
        self.runs(8, |t| self.before[t] || self.now[t], |area| match dirty.last_mut() {
            Some(last) if last[3] == area[1] && last[0].abs_diff(area[0]) + last[2].abs_diff(area[2]) <= 8 * TILE => {
                *last = [last[0].min(area[0]), last[1], last[2].max(area[2]), area[3]];
            }
            _ => dirty.push(area),
        });
        self.dirty = dirty;
    }

    /// Notes that something is drawn between these corners.
    pub fn touch(&mut self, x0: f32, y0: f32, x1: f32, y1: f32) {
        if x1 < 0.0 || y1 < 0.0 {
            return;
        }
        let end = |v: f32, max: usize| (v as usize + 1).min(max).div_ceil(TILE);
        for y in y0.max(0.0) as usize / TILE..end(y1, self.h) {
            for x in x0.max(0.0) as usize / TILE..end(x1, self.w) {
                self.now[y * self.across + x] = true;
            }
        }
    }

    pub fn rect(&mut self, x0: f32, y0: f32, x1: f32, y1: f32, color: u32) {
        let (w, h) = (self.w as f32, self.h as f32);
        let [x0, x1] = [x0, x1].map(|v| v.round().clamp(0.0, w) as usize);
        let [y0, y1] = [y0, y1].map(|v| v.round().clamp(0.0, h) as usize);
        if x0 >= x1 || y0 >= y1 {
            return;
        }
        for y in y0..y1 {
            self.color[y * self.w + x0..y * self.w + x1].fill(color);
        }
        self.touch(x0 as f32, y0 as f32, (x1 - 1) as f32, (y1 - 1) as f32);
    }

    /// Line one pixel wide, clipped to the picture.
    pub fn line(&mut self, a: [f32; 2], b: [f32; 2], color: u32) {
        let d = [b[0] - a[0], b[1] - a[1]];
        let max = [self.w as f32 - 1.0, self.h as f32 - 1.0];
        let (mut t0, mut t1) = (0.0f32, 1.0f32);
        for k in 0..2 {
            if d[k].abs() < 1e-6 {
                if a[k] < 0.0 || a[k] > max[k] {
                    return;
                }
            } else {
                let (p, q) = (-a[k] / d[k], (max[k] - a[k]) / d[k]);
                t0 = t0.max(p.min(q));
                t1 = t1.min(p.max(q));
            }
        }
        if t0 > t1 {
            return;
        }
        let at = |t: f32| [a[0] + d[0] * t, a[1] + d[1] * t];
        let (p, q) = (at(t0), at(t1));
        let n = (q[0] - p[0]).abs().max((q[1] - p[1]).abs()).ceil().max(1.0);
        let step = [(q[0] - p[0]) / n, (q[1] - p[1]) / n];
        for i in 0..=n as usize {
            let x = (p[0] + step[0] * i as f32 + 0.5) as usize;
            let y = (p[1] + step[1] * i as f32 + 0.5) as usize;
            let (x, y) = (x.min(self.w - 1), y.min(self.h - 1));
            self.color[y * self.w + x] = color;
            self.now[y / TILE * self.across + x / TILE] = true;
        }
    }
}

/// Fully saturated colour for a hue in turns, scaled by `value`.
pub fn hue(h: f32, value: f32) -> [f32; 3] {
    [0.0, 2.0 / 3.0, 1.0 / 3.0].map(|o| (((h + o).fract() * 6.0 - 3.0).abs() - 1.0).clamp(0.0, 1.0) * value)
}

/// Something that drifts over the screen and bounces off the edges.
pub struct Floater {
    pub pos: [f32; 2],
    vel: [f32; 2],
    speed: f32,
}

impl Floater {
    /// `speed` is in pixels per second.
    pub fn new(range: [f32; 2], speed: f32, rng: &mut Rng) -> Self {
        let pos = range.map(|r| r.max(0.0) * rng.unit());
        let vel = [0; 2].map(|_| speed * (0.6 + 0.8 * rng.unit()) * if rng.below(2) == 0 { 1.0 } else { -1.0 });
        Floater { pos, vel, speed }
    }

    /// Moves within `0..range`; every bounce changes the speed a little.
    pub fn advance(&mut self, dt: f32, range: [f32; 2], rng: &mut Rng) {
        for k in 0..2 {
            self.pos[k] += self.vel[k] * dt;
            let max = range[k].max(0.0);
            if self.pos[k] < 0.0 || self.pos[k] > max {
                self.pos[k] = self.pos[k].clamp(0.0, max);
                let away = if self.pos[k] > 0.0 { -1.0 } else { 1.0 };
                self.vel[k] = away * self.speed * (0.6 + 0.8 * rng.unit());
            }
        }
    }
}

/// Draws a lit 3D object somewhere on a canvas.
pub struct Stage {
    pub canvas: Canvas,
    /// Nearest z divided by z, for the area of the object only.
    depth: Vec<u16>,
    left: usize,
    top: usize,
    width: usize,
    center: [f32; 2],
    focal: f32,
}

impl Stage {
    pub fn new(w: usize, h: usize) -> Self {
        Stage { canvas: Canvas::new(w, h, 0), depth: Vec::new(), left: 0, top: 0, width: 0, center: [0.0; 2], focal: 1.0 }
    }

    /// Starts a picture seen through a lens at `center` (pixels). `focal` is
    /// the size in pixels of something 1 unit large at distance 1.
    pub fn begin(&mut self, center: [f32; 2], focal: f32) {
        self.canvas.begin();
        self.center = center;
        self.focal = focal;
    }

    /// Draws triangles of `(position, colour or texture position)`, with x
    /// right, y up and z away from the camera, and ends the picture. `shade`
    /// returns `None` for holes.
    pub fn draw(&mut self, triangles: &[[Vertex; 3]], shade: impl Fn([f32; 3]) -> Option<u32>) {
        let (hw, hh) = (self.canvas.w as f32 / 2.0, self.canvas.h as f32 / 2.0);
        let mut bounds = [f32::MAX, f32::MAX, f32::MIN, f32::MIN];
        let mut near = f32::MAX;
        for v in triangles.iter().flatten() {
            let [x, y, z] = v.pos;
            near = near.min(z);
            let (x, y) = (self.center[0] + self.focal * x / z, self.center[1] - self.focal * y / z);
            bounds = [bounds[0].min(x), bounds[1].min(y), bounds[2].max(x), bounds[3].max(y)];
        }
        let (w, h) = (self.canvas.w, self.canvas.h);
        let [left, top] = [(bounds[0].max(0.0) as usize).min(w), (bounds[1].max(0.0) as usize).min(h)];
        let [right, bottom] =
            [((bounds[2] + 2.0).max(0.0) as usize).min(w), ((bounds[3] + 2.0).max(0.0) as usize).min(h)];
        if left >= right || top >= bottom {
            return self.canvas.end();
        }
        self.canvas.touch(bounds[0], bounds[1], bounds[2] + 1.0, bounds[3] + 1.0);
        self.left = left;
        self.top = top;
        self.width = right - left;
        self.depth.clear();
        self.depth.resize(self.width * (bottom - top), 0);

        let (depth, width) = (std::cell::Cell::from_mut(&mut self.depth[..]).as_slice_of_cells(), self.width);
        let shift = [self.center[0] - hw, self.center[1] - hh];
        // Express the lens in the rasteriser's own projection.
        let lens = |v: &Vertex| Vertex {
            pos: [
                (v.pos[0] * self.focal + shift[0] * v.pos[2]) / hh,
                (v.pos[1] * self.focal - shift[1] * v.pos[2]) / hh,
                v.pos[2],
            ],
            attr: v.attr,
        };
        let mut frame = Frame { width: w, height: h, color: &mut self.canvas.color };
        for t in triangles {
            frame.triangle_cut(
                &[lens(&t[0]), lens(&t[1]), lens(&t[2])],
                &mut |x, y, iz| {
                    // Rounding can put a pixel just outside the bounds.
                    let (x, y) = (x.wrapping_sub(left), y.wrapping_sub(top));
                    x < width && depth.get(y.wrapping_mul(width).wrapping_add(x)).is_some_and(|d| scaled(iz * near) > d.get())
                },
                &mut |x, y, iz| depth[(y - top) * width + x - left].set(scaled(iz * near)),
                &|a, _| shade(a),
            );
        }
        self.canvas.end();
    }
}

fn scaled(iz: f32) -> u16 {
    (iz * 65535.0) as u16
}

/// Rotates around x, then y, then z (radians).
pub fn rotate(p: [f32; 3], [x, y, z]: [f32; 3]) -> [f32; 3] {
    let turn = |a: f32, b: f32, angle: f32| {
        let (s, c) = angle.sin_cos();
        (a * c - b * s, a * s + b * c)
    };
    let [mut px, mut py, mut pz] = p;
    (py, pz) = turn(py, pz, x);
    (pz, px) = turn(pz, px, y);
    (px, py) = turn(px, py, z);
    [px, py, pz]
}

pub fn normalize(v: [f32; 3]) -> [f32; 3] {
    let l = v.iter().map(|x| x * x).sum::<f32>().sqrt().max(1e-9);
    v.map(|x| x / l)
}

pub fn dot(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

pub fn cross(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

/// Light on a surface seen from the front. The normal is in view space with z
/// towards the viewer, and both sides of the surface are lit.
pub fn lit(normal: [f32; 3], color: [f32; 3], shine: f32) -> [f32; 3] {
    let n = if normal[2] < 0.0 { normal.map(|v| -v) } else { normal };
    let light = normalize([0.25, 0.35, 1.0]);
    let half = normalize([light[0], light[1], light[2] + 1.0]);
    let d = dot(n, light).max(0.0);
    let s = shine * dot(n, half).max(0.0).powi(30);
    color.map(|c| (c * (0.06 + 0.94 * d) + s).min(1.0))
}
