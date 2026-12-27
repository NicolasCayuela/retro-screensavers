//! 3D Pipes. One pipe at a time grows through a grid with tight elbows; when
//! it is boxed in, another one starts in a new colour. After five pipes the
//! picture dissolves and a new scene starts.
//!
//! Geometry, lighting, materials and direction choice follow Microsoft's
//! OpenGL sample as documented by the SspipesSharp port. The growth speed was
//! measured on a capture of the Windows 95 screensaver.

use std::f32::consts::{PI, SQRT_2};

use crate::raster::{pack, Frame, Vertex, NEAR};
use crate::rng::Rng;
use crate::settings::Settings;
use crate::{Area, Effect};

type V3 = [f32; 3];

/// Distance between two grid nodes; the pipe radius is 1.
const SPACING: f32 = 7.0;
const RADIUS: f32 = 1.0;
/// Camera distance from the centre of the grid.
const VIEW_Z: f32 = 75.0;
/// Nodes along the longer side of the screen, and in depth.
const NODES: i32 = 15;
/// Fewest nodes across the short side.
const FEWEST: i32 = 8;
const STEPS_PER_SEC: f64 = 13.0;
/// View rotation added for each new scene, in degrees.
const SCENE_TURN: f32 = 9.73156;
/// Depth scale: nothing comes nearer than 4 units.
const DEPTH: f32 = 4.0 * 65535.0;
const SLICES: usize = 16;
const DISSOLVE_SECS: f64 = 0.8;

const DIRS: [[i32; 3]; 6] = [[1, 0, 0], [-1, 0, 0], [0, 1, 0], [0, -1, 0], [0, 0, 1], [0, 0, -1]];

struct Material {
    ambient: V3,
    diffuse: V3,
    specular: V3,
    shininess: f32,
}

const fn mat(ambient: V3, diffuse: V3, specular: V3, shininess: f32) -> Material {
    Material { ambient, diffuse, specular, shininess: shininess * 128.0 }
}

/// The classic OpenGL "teapot" materials the original picks from.
const MATERIALS: [Material; 16] = [
    mat([0.0215, 0.1745, 0.0215], [0.07568, 0.61424, 0.07568], [0.633, 0.7278, 0.633], 0.6),
    mat([0.135, 0.2225, 0.1575], [0.54, 0.89, 0.63], [0.3162, 0.3162, 0.3162], 0.1),
    mat([0.25, 0.20725, 0.20725], [1.0, 0.829, 0.829], [0.2966, 0.2966, 0.2966], 0.088),
    mat([0.1745, 0.01175, 0.01175], [0.61424, 0.04136, 0.04136], [0.7278, 0.627, 0.627], 0.6),
    mat([0.1, 0.18725, 0.1745], [0.396, 0.74151, 0.69102], [0.2973, 0.3083, 0.3067], 0.1),
    mat([0.3294, 0.2235, 0.0275], [0.7804, 0.5686, 0.1137], [0.9922, 0.9412, 0.8078], 0.218),
    mat([0.2125, 0.1275, 0.054], [0.714, 0.4284, 0.18144], [0.3935, 0.2719, 0.1667], 0.2),
    mat([0.19125, 0.0735, 0.0225], [0.7038, 0.27048, 0.0828], [0.2568, 0.1376, 0.086], 0.1),
    mat([0.24725, 0.1995, 0.0745], [0.75164, 0.60648, 0.22648], [0.6283, 0.5558, 0.3661], 0.4),
    mat([0.19225, 0.19225, 0.19225], [0.50754, 0.50754, 0.50754], [0.5083, 0.5083, 0.5083], 0.4),
    mat([0.0, 0.1, 0.06], [0.0, 0.5098, 0.5098], [0.502, 0.502, 0.502], 0.25),
    mat([0.0, 0.0, 0.0], [0.55, 0.55, 0.55], [0.7, 0.7, 0.7], 0.25),
    mat([0.0, 0.0, 0.0], [0.5, 0.5, 0.0], [0.6, 0.6, 0.5], 0.25),
    mat([0.0, 0.05, 0.05], [0.4, 0.5, 0.5], [0.04, 0.7, 0.7], 0.078),
    mat([0.0, 0.05, 0.0], [0.4, 0.5, 0.4], [0.04, 0.7, 0.04], 0.078),
    mat([0.05, 0.05, 0.05], [0.5, 0.5, 0.5], [0.7, 0.7, 0.7], 0.078),
];

fn add(a: V3, b: V3, k: f32) -> V3 {
    [a[0] + b[0] * k, a[1] + b[1] * k, a[2] + b[2] * k]
}
fn cross(a: V3, b: V3) -> V3 {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}
fn dot(a: V3, b: V3) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn unit(d: usize) -> V3 {
    DIRS[d].map(|v| v as f32)
}

/// Frame that persists between draws: like the original, only new pieces are
/// drawn on top of what is already there.
struct Canvas {
    w: usize,
    h: usize,
    color: Vec<u32>,
    /// `DEPTH / z`: larger is nearer, 0 is empty.
    depth: Vec<u16>,
    /// Changed area since the last frame: left, top, right, bottom.
    dirty: [usize; 4],
    yaw: f32,
    /// Distance of the camera from the middle.
    away: f32,
}

impl Canvas {
    fn new(w: usize, h: usize) -> Self {
        Canvas { w, h, color: vec![0; w * h], depth: vec![0; w * h], dirty: [0, 0, w, h], yaw: 0.0, away: VIEW_Z * (h as f32 / w as f32).max(1.0).sqrt() }
    }

    /// Lights a vertex (position, normal) and moves it to view space.
    fn vertex(&self, p: V3, n: V3, m: &Material) -> Vertex {
        let (s, c) = self.yaw.sin_cos();
        let rot = |v: V3| [v[0] * c + v[2] * s, v[1], -v[0] * s + v[2] * c];
        let (p, n) = (rot(p), rot(n));
        let light = [0.4575, 0.4575, 0.7625];
        let half = [0.2437, 0.2437, 0.9388];
        let d = dot(n, light).max(0.0);
        let s = if d > 0.0 { dot(n, half).max(0.0).powf(m.shininess) } else { 0.0 };
        let attr = std::array::from_fn(|k| {
            // Some materials have no ambient light at all, which made whole
            // pipes vanish against the black background: keep a minimum.
            (1.1 * m.ambient[k].max(0.25 * m.diffuse[k]) + d * m.diffuse[k] + s * m.specular[k]).min(1.0)
        });
        // OpenGL looks down -z; the rasteriser looks down +z.
        Vertex { pos: [p[0], p[1], self.away - p[2]], attr }
    }

    /// Grows the changed area to include these points.
    fn touch<'a>(&mut self, points: impl Iterator<Item = &'a Vertex>) {
        let (hw, hh) = (self.w as f32 / 2.0, self.h as f32 / 2.0);
        for v in points {
            let [x, y, z] = v.pos;
            if z < NEAR {
                self.dirty = [0, 0, self.w, self.h];
                return;
            }
            let (x, y) = ((hw + hh * x / z).max(0.0) as usize, (hh - hh * y / z).max(0.0) as usize);
            let d = &mut self.dirty;
            *d = [d[0].min(x), d[1].min(y), d[2].max((x + 1).min(self.w)), d[3].max((y + 1).min(self.h))];
        }
    }

    /// Joins `rows + 1` rings of `SLICES` points. `f(row, slice)` is the
    /// position and normal, with `slice` as an angle and `row` in 0..1.
    fn surface(&mut self, rows: usize, m: &Material, f: impl Fn(f32, f32) -> (V3, V3)) {
        let ring = |canvas: &Canvas, j: usize| -> Vec<Vertex> {
            (0..=SLICES)
                .map(|i| {
                    let (p, n) = f(j as f32 / rows as f32, 2.0 * PI * i as f32 / SLICES as f32);
                    canvas.vertex(p, n, m)
                })
                .collect()
        };
        let mut a = ring(self, 0);
        for j in 1..=rows {
            let b = ring(self, j);
            self.touch(a.iter().chain(&b));
            let (w, depth) = (self.w, &mut self.depth);
            let mut frame = Frame { width: w, height: self.h, color: &mut self.color };
            let mut visible = |x: usize, y: usize, iz: f32| {
                let (new, old) = ((iz * DEPTH) as u16, &mut depth[y * w + x]);
                let nearer = new >= *old;
                if nearer {
                    *old = new;
                }
                nearer
            };
            let shade = |c: V3, _| pack(c);
            for i in 0..SLICES {
                frame.triangle(&[a[i], a[i + 1], b[i]], &mut visible, &shade);
                frame.triangle(&[b[i], a[i + 1], b[i + 1]], &mut visible, &shade);
            }
            a = b;
        }
    }

    fn cylinder(&mut self, a: V3, b: V3, dir: usize, m: &Material) {
        let u = unit((dir + 2) % 6);
        let v = cross(unit(dir), u);
        self.surface(4, m, |t, angle| {
            let n = add(u.map(|x| x * angle.cos()), v, angle.sin());
            (add(add(a, [b[0] - a[0], b[1] - a[1], b[2] - a[2]], t), n, RADIUS), n)
        });
    }

    fn sphere(&mut self, c: V3, m: &Material) {
        let r = SQRT_2 * RADIUS / (PI / SLICES as f32).cos();
        self.surface(SLICES, m, |t, angle| {
            let (s, co) = (t * PI).sin_cos();
            let n = [s * angle.sin(), s * angle.cos(), co];
            (add(c, n, r), n)
        });
    }

    /// Quarter turn whose bend radius equals the pipe radius: sharp inside,
    /// rounded outside, which is the recognisable 3D Pipes elbow.
    fn elbow(&mut self, c: V3, from: usize, to: usize, m: &Material) {
        let z = unit(to);
        let y = unit(from).map(|v| -v);
        let x = cross(y, z);
        self.surface(SLICES / 2, m, |t, angle| {
            let (sa, ca) = (t * PI / 2.0).sin_cos();
            let (st, ct) = angle.sin_cos();
            let back = RADIUS * (ct - 1.0);
            let offset: V3 = std::array::from_fn(|k| {
                x[k] * RADIUS * st + y[k] * (RADIUS + back * sa) + z[k] * (RADIUS + back * ca)
            });
            let n = std::array::from_fn(|k| x[k] * st + y[k] * ct * sa + z[k] * ct * ca);
            (add(c, offset, 1.0), n)
        });
    }
}

struct Pipe {
    pos: [i32; 3],
    dir: usize,
    /// How strongly this pipe prefers going straight.
    straight: usize,
    material: usize,
    started: bool,
}

pub struct Pipes {
    canvas: Canvas,
    size: [i32; 3],
    used: Vec<bool>,
    pipe: Pipe,
    drawn: usize,
    /// Materials for the next pipes, so that they do not repeat.
    materials: Vec<usize>,
    next_yaw: f32,
    timer: f64,
    /// Blocks still to clear while dissolving, and the total.
    dissolve: Option<(Vec<usize>, usize)>,
    block: usize,
    steps_per_sec: f64,
    joints: i32,
    pipes_per_scene: usize,
}

impl Pipes {
    fn node(&self, p: [i32; 3]) -> Option<usize> {
        let s = self.size;
        (0..3)
            .all(|k| (0..s[k]).contains(&p[k]))
            .then(|| (p[0] + s[0] * (p[1] + s[1] * p[2])) as usize)
    }

    fn free(&self, p: [i32; 3], d: usize) -> bool {
        let q = std::array::from_fn(|k| p[k] + DIRS[d][k]);
        self.node(q).is_some_and(|i| !self.used[i])
    }

    fn world(&self, p: [i32; 3]) -> V3 {
        std::array::from_fn(|k| (p[k] as f32 - (self.size[k] - 1) as f32 / 2.0) * SPACING)
    }

    fn new_pipe(&mut self, rng: &mut Rng) {
        let empty: Vec<usize> = (0..self.used.len()).filter(|&i| !self.used[i]).collect();
        if empty.is_empty() {
            self.drawn = self.pipes_per_scene;
            return;
        }
        if self.materials.is_empty() {
            self.materials = (0..MATERIALS.len()).collect();
            rng.shuffle(&mut self.materials);
        }
        let i = empty[rng.below(empty.len())];
        self.used[i] = true;
        let (i, s) = (i as i32, self.size);
        self.pipe = Pipe {
            pos: [i % s[0], i / s[0] % s[1], i / (s[0] * s[1])],
            dir: rng.below(6),
            straight: if rng.below(20) == 0 { 25 + rng.below(76) } else { 1 + rng.below(4) },
            material: self.materials.pop().unwrap(),
            started: false,
        };
    }

    fn new_scene(&mut self, rng: &mut Rng) {
        self.canvas.color.fill(0);
        self.canvas.depth.fill(0);
        self.canvas.dirty = [0, 0, self.canvas.w, self.canvas.h];
        self.canvas.yaw = self.next_yaw.to_radians();
        self.next_yaw = (self.next_yaw + SCENE_TURN) % 360.0;
        self.used.fill(false);
        self.drawn = 0;
        self.new_pipe(rng);
    }

    /// Grows the pipe by one node, or ends it when it is boxed in.
    fn step(&mut self, rng: &mut Rng) {
        let old = self.pipe.dir;
        let pos = self.pipe.pos;
        let straight = if self.free(pos, old) { self.pipe.straight } else { 0 };
        let turns: Vec<usize> = (0..6).filter(|&d| d != old && self.free(pos, d)).collect();
        let m = &MATERIALS[self.pipe.material];
        let p = self.world(pos);

        if straight + turns.len() == 0 {
            self.canvas.sphere(p, m);
            self.drawn += 1;
            if self.drawn < self.pipes_per_scene {
                self.new_pipe(rng);
            }
            if self.drawn >= self.pipes_per_scene {
                let (w, h) = (self.canvas.w, self.canvas.h);
                let count = w.div_ceil(self.block) * h.div_ceil(self.block);
                let mut order: Vec<usize> = (0..count).collect();
                rng.shuffle(&mut order);
                self.dissolve = Some((order, count));
            }
            return;
        }

        let pick = rng.below(straight + turns.len());
        let dir = if pick < straight { old } else { turns[pick - straight] };
        let v = unit(dir);
        let mut start = RADIUS;
        if !self.pipe.started {
            self.canvas.sphere(p, m);
        } else if dir != old {
            // "Mixed" uses a ball for one joint in three.
            if self.joints == 1 || (self.joints == 2 && rng.below(3) == 0) {
                self.canvas.sphere(p, m);
            } else {
                self.canvas.elbow(p, old, dir, m);
            }
        } else {
            start = -RADIUS;
        }
        self.canvas.cylinder(add(p, v, start), add(p, v, SPACING - RADIUS), dir, m);

        self.pipe.started = true;
        self.pipe.dir = dir;
        self.pipe.pos = std::array::from_fn(|k| pos[k] + DIRS[dir][k]);
        let i = self.node(self.pipe.pos).unwrap();
        self.used[i] = true;
    }
}

impl Pipes {
    pub fn new(w: usize, h: usize, s: &Settings, rng: &mut Rng) -> Self {
        // The grid matches the screen shape: 15 x 11 x 15 nodes on a 4:3 screen.
        // Very long screens get more nodes along them.
        let (long, short) = (w.max(h) as i32, w.min(h).max(1) as i32);
        let few = (NODES * short / long).max(FEWEST);
        let many = NODES.max(few * long / short).min(8 * NODES);
        let size = if w >= h { [many, few, NODES] } else { [few, many, NODES] };
        let mut pipes = Pipes {
            canvas: Canvas::new(w, h),
            size,
            used: vec![false; (size[0] * size[1] * size[2]) as usize],
            pipe: Pipe { pos: [0; 3], dir: 0, straight: 1, material: 0, started: false },
            drawn: 0,
            materials: Vec::new(),
            next_yaw: 0.0,
            timer: 0.0,
            dissolve: None,
            block: (h / 60).max(2),
            steps_per_sec: STEPS_PER_SEC * s.factor("pipes_speed") as f64,
            joints: s.int("pipes_joints"),
            pipes_per_scene: s.int("pipes_count") as usize,
        };
        pipes.new_scene(rng);
        pipes
    }
}

impl Effect for Pipes {
    fn update(&mut self, dt: f64, rng: &mut Rng) -> bool {
        let (w, h) = (self.canvas.w, self.canvas.h);
        self.canvas.dirty = if self.dissolve.is_some() { [0, 0, w, h] } else { [w, h, 0, 0] };
        if let Some((order, total)) = &mut self.dissolve {
            let n = ((*total as f64 * dt / DISSOLVE_SECS).ceil() as usize).min(order.len());
            let b = self.block;
            let cols = w.div_ceil(b);
            for i in order.drain(order.len() - n..) {
                let (x, y) = (i % cols * b, i / cols * b);
                for row in y..(y + b).min(h) {
                    self.canvas.color[row * w + x..row * w + (x + b).min(w)].fill(0);
                }
            }
            if order.is_empty() {
                self.dissolve = None;
                self.timer = 0.0;
                self.new_scene(rng);
            }
            return true;
        }
        self.timer += dt * self.steps_per_sec;
        let changed = self.timer >= 1.0;
        while self.timer >= 1.0 && self.dissolve.is_none() {
            self.timer -= 1.0;
            self.step(rng);
        }
        changed
    }

    fn pixels(&self) -> &[u32] {
        &self.canvas.color
    }

    fn dirty(&self) -> Option<&[Area]> {
        Some(std::slice::from_ref(&self.canvas.dirty))
    }

    fn frame_secs(&self) -> f64 {
        if self.dissolve.is_some() {
            1.0 / 60.0
        } else {
            // Sleep until the next pipe segment is due.
            ((1.0 - self.timer) / self.steps_per_sec).clamp(0.001, 0.2)
        }
    }
}
