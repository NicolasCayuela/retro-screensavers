//! 3D Maze. The walls rise, the camera follows the right-hand wall past a
//! Start button, a wandering rat, floating "OpenGL" signs and grey solids that
//! turn the world upside down, until it finds the smiley. Then the walls sink
//! and a new maze begins.
//!
//! Proportions and speeds were measured on a capture of the original; the
//! list of objects follows the WebGL recreation by ibid-11962.

use std::f32::consts::{FRAC_PI_2, PI, TAU};

use crate::raster::{pack, Frame, Vertex};
use crate::rng::Rng;
use crate::settings::Settings;
use crate::textures::{self, Mipmap, Texture};
use crate::Effect;

type V3 = [f32; 3];

/// Wall height, with cells 1 wide. The eye is halfway up.
const WALL_H: f32 = 0.55;
const EYE: f32 = WALL_H / 2.0;
/// Cells per second and radians per second.
const WALK: f32 = 0.8;
const TURN: f32 = 300.0 * PI / 180.0;
const RISE_SECS: f32 = 1.0;
const FLIP_SECS: f32 = 1.5;

/// East, south, west, north: `d + 1` is a right turn (y grows southwards).
const DIRS: [[i32; 2]; 4] = [[1, 0], [0, 1], [-1, 0], [0, -1]];

/// Perfect maze: `open[cell][d]` tells whether side `d` has no wall.
struct Grid {
    n: usize,
    open: Vec<[bool; 4]>,
}

impl Grid {
    fn neighbour(&self, c: usize, d: usize) -> Option<usize> {
        let n = self.n as i32;
        let (x, y) = (c as i32 % n + DIRS[d][0], c as i32 / n + DIRS[d][1]);
        ((0..n).contains(&x) && (0..n).contains(&y)).then(|| (y * n + x) as usize)
    }

    fn generate(n: usize, rng: &mut Rng) -> Self {
        let mut g = Grid { n, open: vec![[false; 4]; n * n] };
        let mut seen = vec![false; n * n];
        let mut stack = vec![rng.below(n * n)];
        seen[stack[0]] = true;
        while let Some(&c) = stack.last() {
            let next: Vec<(usize, usize)> =
                (0..4).filter_map(|d| Some((d, g.neighbour(c, d)?))).filter(|&(_, m)| !seen[m]).collect();
            if next.is_empty() {
                stack.pop();
                continue;
            }
            let (d, m) = next[rng.below(next.len())];
            g.open[c][d] = true;
            g.open[m][(d + 2) % 4] = true;
            seen[m] = true;
            stack.push(m);
        }
        g
    }

    /// Follows a ray and reports the walls it meets, nearest first, until
    /// `hit(distance, cell, side)` returns false or the ray leaves the maze.
    fn cast(&self, from: [f32; 2], ray: [f32; 2], mut hit: impl FnMut(f32, usize, usize) -> bool) {
        let mut cell = from[1] as usize * self.n + from[0] as usize;
        // Distance to the next grid line, and between lines, on each axis.
        let step = ray.map(|r| 1.0 / r.abs().max(1e-9));
        let mut next: [f32; 2] = std::array::from_fn(|k| {
            let f = from[k].fract();
            step[k] * if ray[k] > 0.0 { 1.0 - f } else { f }
        });
        loop {
            let k = (next[1] < next[0]) as usize;
            let side = k + if ray[k] > 0.0 { 0 } else { 2 };
            if !self.open[cell][side] && !hit(next[k], cell, side) {
                return;
            }
            let Some(c) = self.neighbour(cell, side) else { return };
            cell = c;
            next[k] += step[k];
        }
    }

    /// Number of cells to walk from `from` to every cell.
    fn steps(&self, from: usize) -> Vec<usize> {
        let mut steps = vec![usize::MAX; self.n * self.n];
        let mut queue = std::collections::VecDeque::from([from]);
        steps[from] = 0;
        while let Some(c) = queue.pop_front() {
            for d in (0..4).filter(|&d| self.open[c][d]) {
                if let Some(next) = self.neighbour(c, d).filter(|&next| steps[next] == usize::MAX) {
                    steps[next] = steps[c] + 1;
                    queue.push_back(next);
                }
            }
        }
        steps
    }

    fn center(&self, c: usize) -> [f32; 2] {
        [(c % self.n) as f32 + 0.5, (c / self.n) as f32 + 0.5]
    }
}

/// Something that follows the right-hand wall.
struct Walker {
    cell: usize,
    dir: usize,
    /// Distance travelled from `cell` towards the next one, 0..1.
    t: f32,
    /// Angle still to turn before moving on.
    turn: f32,
}

impl Walker {
    fn new(cell: usize, g: &Grid) -> Self {
        let dir = (0..4).find(|&d| g.open[cell][d]).unwrap_or(0);
        Walker { cell, dir, t: 0.0, turn: 0.0 }
    }

    fn pos(&self, g: &Grid) -> [f32; 2] {
        let c = g.center(self.cell);
        [c[0] + DIRS[self.dir][0] as f32 * self.t, c[1] + DIRS[self.dir][1] as f32 * self.t]
    }

    fn angle(&self) -> f32 {
        self.dir as f32 * FRAC_PI_2 - self.turn
    }

    /// Returns true on arrival at the centre of a new cell.
    fn advance(&mut self, dt: f32, speed: f32, g: &Grid) -> bool {
        let step = TURN * dt * speed / WALK;
        if self.turn.abs() > step {
            self.turn -= step * self.turn.signum();
            return false;
        }
        self.turn = 0.0;
        self.t += speed * dt;
        if self.t < 1.0 {
            return false;
        }
        let over = self.t - 1.0;
        self.cell = g.neighbour(self.cell, self.dir).unwrap_or(self.cell);
        // Right, ahead, left, else turn round.
        let k = [1, 0, 3, 2].into_iter().find(|k| g.open[self.cell][(self.dir + k) % 4]).unwrap_or(2);
        self.dir = (self.dir + k) % 4;
        self.turn = [0.0, FRAC_PI_2, PI, -FRAC_PI_2][k];
        // Straight on, keep an even pace.
        self.t = if k == 0 { over.min(0.9) } else { 0.0 };
        true
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Phase {
    Rise,
    Walk,
    Flip,
    Sink,
}

/// Flat faces of a solid, as triangle fans.
type Solid = Vec<Vec<V3>>;

struct Tri {
    v: [Vertex; 3],
    /// `None` is a flat grey given by the third attribute.
    sprite: Option<usize>,
}

/// A wall crossed by the ray of one screen column.
struct Hit {
    /// Distance along the view direction.
    z: f32,
    /// Position along the wall, 0..1.
    u: f32,
    /// Change of `u` per column.
    du: f32,
    surface: usize,
}

/// Where the camera is and what each column of the screen sees.
struct View {
    eye: [f32; 2],
    sin: f32,
    cos: f32,
    /// Half the height of the screen, which is also the focal length.
    focal: f32,
    /// Current wall height.
    height: f32,
    hits: Vec<Hit>,
    /// `hits` of column `i` are `starts[i]..starts[i + 1]`.
    starts: Vec<usize>,
}

impl View {
    fn ray(&self, s: f32) -> [f32; 2] {
        [self.cos - self.sin * s, self.sin + self.cos * s]
    }

    fn column(&self, i: usize) -> &[Hit] {
        &self.hits[self.starts[i]..self.starts[i + 1]]
    }

    /// Distance of what is seen at `x, y` pixels from the centre of the screen
    /// (y down).
    fn depth(&self, x: f32, y: f32) -> f32 {
        let i = (x + (self.starts.len() - 1) as f32 / 2.0) as usize;
        let hits = self.column(i.min(self.starts.len() - 2));
        for h in hits {
            let scale = self.focal / h.z;
            if ((EYE - self.height) * scale..EYE * scale).contains(&y) {
                return h.z;
            }
        }
        EYE * self.focal / y.abs()
    }
}

/// Texture coordinate where 2^32 is one repeat, so wrapping is free.
fn fixed(v: f32) -> u32 {
    (v * 4294967296.0) as i64 as u32
}

/// Whole part of the base 2 logarithm.
fn log2(v: f32) -> i32 {
    (v.to_bits() >> 23) as i32 - 127
}

const WALL: usize = 0;
const FLOOR: usize = 1;
const CEILING: usize = 2;
const PICTURE: usize = 3;
const START: usize = 4;
const SMILEY: usize = 5;
const OPENGL: usize = 6;
const RAT: usize = 7;

pub struct MazeSaver {
    w: usize,
    h: usize,
    color: Vec<u32>,
    /// Larger unrolled picture, only while flipping.
    still: Vec<u32>,
    /// Opaque textures, indexed by `WALL` to `PICTURE`.
    surfaces: [Mipmap; 4],
    /// Textures with holes, from `START` on.
    sprites: [Texture; 4],
    solids: [Solid; 4],
    speed: f32,
    objects: bool,

    grid: Grid,
    camera: Walker,
    rat: Walker,
    phase: Phase,
    /// Seconds since the current phase began.
    phase_time: f32,
    upside_down: bool,
    spin: f32,
    start: usize,
    finish: usize,
    signs: Vec<usize>,
    /// Cell and shape of each floating solid.
    floating: Vec<(usize, usize)>,
    pictures: Vec<(usize, usize)>,
}

impl MazeSaver {
    fn new_maze(&mut self, rng: &mut Rng) {
        let n = self.grid.n;
        self.grid = Grid::generate(n, rng);
        let mut cells: Vec<usize> = (0..n * n).collect();
        rng.shuffle(&mut cells);
        self.camera = Walker::new(cells.pop().unwrap(), &self.grid);
        self.start = self.grid.neighbour(self.camera.cell, self.camera.dir).unwrap();
        cells.retain(|&c| c != self.start);
        // The way out is never just around the corner.
        let steps = self.grid.steps(self.camera.cell);
        let far = (0..cells.len()).find(|&i| steps[cells[i]] >= 2 * n);
        let far = far.or_else(|| (0..cells.len()).max_by_key(|&i| steps[cells[i]]));
        self.finish = cells.swap_remove(far.unwrap());
        self.rat = Walker::new(cells.pop().unwrap(), &self.grid);
        let few = n * n / 16;
        self.signs = cells.split_off(cells.len() - few.min(3));
        self.floating = cells.iter().take(few.min(6)).map(|&c| (c, rng.below(4))).collect();
        let mut walls: Vec<(usize, usize)> = (0..n * n)
            .flat_map(|c| (0..4).map(move |d| (c, d)))
            .filter(|&(c, d)| !self.grid.open[c][d])
            .collect();
        rng.shuffle(&mut walls);
        walls.truncate(3);
        self.pictures = walls;
        self.phase = Phase::Rise;
        self.phase_time = 0.0;
        self.upside_down = false;
    }

    fn render(&mut self) {
        let (sin, cos) = self.camera.angle().sin_cos();
        let rise = match self.phase {
            Phase::Rise => self.phase_time / RISE_SECS,
            Phase::Sink => 1.0 - self.phase_time / RISE_SECS,
            _ => 1.0,
        }
        .clamp(0.001, 1.0);
        let mut view = View {
            eye: self.camera.pos(&self.grid),
            sin,
            cos,
            focal: self.h as f32 / 2.0,
            height: WALL_H * rise,
            hits: Vec::new(),
            starts: vec![0],
        };
        let roll = if self.phase == Phase::Flip { PI * self.phase_time / FLIP_SECS } else { 0.0 };

        // While rolling, pixels can come from beyond the sides of the screen.
        let (w, h) = (self.w, self.h);
        let columns = if roll == 0.0 { w } else { (w as f32).hypot(h as f32) as usize + 2 };
        let see_over = rise < 1.0;
        for i in 0..columns {
            let ray = view.ray((i as f32 + 0.5 - columns as f32 / 2.0) / view.focal);
            self.grid.cast(view.eye, ray, |z, cell, side| {
                let m = self.grid.center(cell);
                let along = DIRS[(side + 1) % 4].map(|v| v as f32);
                let p = [0, 1].map(|k| (view.eye[k] + ray[k] * z - m[k]) * along[k]);
                let facing = ray[side % 2].abs().max(1e-3);
                let surface = if self.pictures.contains(&(cell, side)) { PICTURE } else { WALL };
                view.hits.push(Hit { z, u: p[0] + p[1] + 0.5, du: z / (facing * view.focal), surface });
                see_over
            });
            view.starts.push(view.hits.len());
        }

        let (sr, cr) = roll.sin_cos();
        // Pixel to position from the centre in the unrolled picture.
        let (hw, hh) = (w as f32 / 2.0, h as f32 / 2.0);
        let unroll = move |x: usize, y: usize| {
            let (x, y) = (x as f32 + 0.5 - hw, y as f32 + 0.5 - hh);
            (x * cr - y * sr, x * sr + y * cr)
        };
        let level = roll == 0.0 && rise == 1.0;
        if level {
            draw_level(&mut self.color, w, &view, &self.surfaces, true);
        } else if rise < 1.0 {
            draw_level(&mut self.color, w, &view, &self.surfaces, false);
            self.draw_low_walls(&view);
        } else {
            // Turning the whole picture is the same as rolling the camera.
            // The maze stands still meanwhile, so it is drawn only once.
            if self.still.is_empty() {
                self.still = vec![0; columns * columns];
                draw_level(&mut self.still, columns, &view, &self.surfaces, true);
            }
            let centre = columns as f32 / 2.0;
            let (du, dv) = ((cr * 65536.0) as i32, (sr * 65536.0) as i32);
            for (y, row) in self.color.chunks_exact_mut(w).enumerate() {
                let (cx, cy) = unroll(0, y);
                let (mut u, mut v) = (((cx + centre) * 65536.0) as i32, ((cy + centre) * 65536.0) as i32);
                for pixel in row {
                    *pixel = self.still[(v >> 16) as usize * columns + (u >> 16) as usize];
                    u += du;
                    v += dv;
                }
            }
        }
        if roll == 0.0 {
            self.still = Vec::new();
        }

        let objects = self.objects(&view, rise, roll);
        let mut frame = Frame { width: w, height: h, color: &mut self.color };
        let mut visible = |x: usize, y: usize, iz: f32| {
            if level {
                return iz * view.hits[x].z >= 1.0;
            }
            let (cx, cy) = unroll(x, y);
            iz * view.depth(cx, cy) >= 1.0
        };
        for t in &objects {
            match t.sprite {
                None => frame.triangle(&t.v, &mut visible, &|a, _| pack([a[2]; 3])),
                Some(i) => {
                    let tex = &self.sprites[i - START];
                    // Stay off the border so opposite edges do not bleed in.
                    let sample = |a: V3| tex.sample(a[0].clamp(0.005, 0.995), a[1].clamp(0.005, 0.995));
                    frame.triangle(&t.v, &mut visible, &|a, under| blend(under, sample(a)));
                }
            }
        }
        if self.upside_down {
            self.color.reverse();
        }
    }

    /// Walls that are still rising or already sinking, farthest first because
    /// one can look over the nearer ones.
    fn draw_low_walls(&mut self, view: &View) {
        let hh = view.focal;
        for x in 0..self.w {
            for hit in view.column(x).iter().rev() {
                let scale = hh / hit.z;
                let (top, bottom) = (hh + (EYE - view.height) * scale, hh + EYE * scale);
                let dv = 1.0 / (bottom - top);
                let (texels, bits) = self.surfaces[hit.surface].level(log2(hit.du.max(dv)));
                let u = (fixed(hit.u) as u64 >> (32 - bits)) as usize;
                let first = (top - 0.5).ceil().max(0.0);
                let last = ((bottom - 0.5).ceil() as usize).min(self.h);
                let (mut v, step) = (fixed((first + 0.5 - top) * dv), fixed(dv));
                for y in first as usize..last {
                    self.color[y * self.w + x] = texels[((v as u64 >> (32 - bits)) as usize) << bits | u];
                    v = v.wrapping_add(step);
                }
            }
        }
    }

    /// Solids and camera-facing signs in view space, farthest first.
    fn objects(&self, view: &View, rise: f32, roll: f32) -> Vec<Tri> {
        let (eye, sa, ca) = (view.eye, view.sin, view.cos);
        let (sr, cr) = roll.sin_cos();
        let place = |p: V3, attr: V3| {
            let (dx, dy, vy) = (p[0] - eye[0], p[1] - eye[1], p[2] - EYE);
            let vx = dy * ca - dx * sa;
            Vertex { pos: [vx * cr - vy * sr, vx * sr + vy * cr, dx * ca + dy * sa], attr }
        };
        let distance = |p: [f32; 2]| (p[0] - eye[0]) * ca + (p[1] - eye[1]) * sa;
        let mut groups: Vec<(f32, Vec<Tri>)> = Vec::new();

        let mut signs = vec![(self.grid.center(self.finish), EYE, 0.34, 0.34, SMILEY)];
        if self.objects {
            signs.push((self.grid.center(self.start), EYE, 0.47, 0.28, START));
            signs.push((self.rat.pos(&self.grid), 0.08, 0.36, 0.15, RAT));
            signs.extend(self.signs.iter().map(|&c| (self.grid.center(c), EYE, 0.55, 0.17, OPENGL)));

            let (ss, cs) = self.spin.sin_cos();
            for &(c, shape) in &self.floating {
                let m = self.grid.center(c);
                let faces = &self.solids[shape];
                let mut tris = Vec::new();
                for (i, face) in faces.iter().enumerate() {
                    let grey = 0.08 + 0.5 * i as f32 / faces.len() as f32;
                    let turn = |p: &V3| [p[0] * cs - p[1] * ss, p[0] * ss + p[1] * cs, p[2]].map(|v| v * 0.12);
                    // The solids are convex and centred: a face points away
                    // from the centre, and only near sides are visible.
                    let normal = face.iter().map(turn).fold([0.0; 3], |a, b| std::array::from_fn(|k| a[k] + b[k]));
                    let first = turn(&face[0]);
                    let to_eye = [eye[0] - m[0] - first[0], eye[1] - m[1] - first[1], -first[2]];
                    if (0..3).map(|k| normal[k] * to_eye[k]).sum::<f32>() <= 0.0 {
                        continue;
                    }
                    let v: Vec<Vertex> = face
                        .iter()
                        .map(|p| {
                            let p = turn(p);
                            place([m[0] + p[0], m[1] + p[1], (EYE + p[2]) * rise], [0.0, 0.0, grey])
                        })
                        .collect();
                    tris.extend((2..v.len()).map(|k| Tri { v: [v[0], v[k - 1], v[k]], sprite: None }));
                }
                groups.push((distance(m), tris));
            }
        }
        for (p, z, w, h, sprite) in signs {
            let (x, y) = (-sa * w / 2.0, ca * w / 2.0);
            let (hi, lo) = ((z + h / 2.0) * rise, (z - h / 2.0) * rise);
            let (l, r) = ([p[0] - x, p[1] - y], [p[0] + x, p[1] + y]);
            let a = place([l[0], l[1], hi], [0.0, 0.0, 1.0]);
            let b = place([r[0], r[1], hi], [1.0, 0.0, 1.0]);
            let c = place([r[0], r[1], lo], [1.0, 1.0, 1.0]);
            let d = place([l[0], l[1], lo], [0.0, 1.0, 1.0]);
            groups.push((distance(p), [[a, b, c], [a, c, d]].map(|v| Tri { v, sprite: Some(sprite) }).into()));
        }
        groups.retain(|g| g.0 > -0.2);
        groups.sort_by(|a, b| b.0.total_cmp(&a.0));
        groups.into_iter().flat_map(|g| g.1).collect()
    }
}

/// Draws floor, ceiling and full-height walls for a level camera: each row is
/// at one distance, and each column shows a single wall. Without `walls`, the
/// place of the farthest walls stays black.
fn draw_level(out: &mut [u32], width: usize, view: &View, surfaces: &[Mipmap; 4], walls: bool) {
    struct Column<'a> {
        /// Half the height of the wall on screen.
        half: f32,
        texels: &'a [u32],
        bits: u32,
        u: usize,
        v: u32,
        dv: u32,
    }
    let hh = view.focal;
    // The picture may be larger than the screen.
    let middle = (out.len() / width) as f32 / 2.0;
    let columns: Vec<Column> = (0..width)
        .map(|i| {
            let hit = view.column(i).last().expect("the maze is closed");
            let half = EYE * hh / hit.z;
            let dv = 0.5 / half;
            let (texels, bits) =
                if walls { surfaces[hit.surface].level(log2(hit.du.max(dv))) } else { (&[0][..], 0) };
            Column {
                half,
                texels,
                bits,
                u: (fixed(hit.u) as u64 >> (32 - bits)) as usize,
                v: fixed((0.5 - middle + half) * dv),
                dv: fixed(dv),
            }
        })
        .collect();

    for (y, row) in out.chunks_exact_mut(width).enumerate() {
        let from_centre = y as f32 + 0.5 - middle;
        let q = from_centre.abs().max(0.25);
        let z = EYE * hh / q;
        let surface = &surfaces[if from_centre > 0.0 { FLOOR } else { CEILING }];
        let (texels, bits) = surface.level(log2(z / q));
        let shift = 32 - bits;
        let mask = texels.len() - 1;
        let left = view.ray((0.5 - width as f32 / 2.0) / hh);
        let [u0, v0] = [0, 1].map(|k| fixed(view.eye[k] + z * left[k]));
        let (du, dv) = (fixed(-view.sin * z / hh), fixed(view.cos * z / hh));

        let mut x = 0;
        while x < row.len() {
            let start = x;
            while x < row.len() && columns[x].half > q {
                let c = &columns[x];
                let v = c.v.wrapping_add(c.dv.wrapping_mul(y as u32));
                row[x] = c.texels[((v as u64 >> (32 - c.bits)) as usize) << c.bits | c.u];
                x += 1;
            }
            let mut u = u0.wrapping_add(du.wrapping_mul(x as u32));
            let mut v = v0.wrapping_add(dv.wrapping_mul(x as u32));
            while x < row.len() && columns[x].half <= q {
                row[x] = texels[((v as u64 >> shift << bits | u as u64 >> shift) as usize) & mask];
                u = u.wrapping_add(du);
                v = v.wrapping_add(dv);
                x += 1;
            }
            debug_assert!(x > start);
        }
    }
}

/// Puts an ARGB colour over an opaque one.
fn blend(under: u32, over: u32) -> u32 {
    let k = (over >> 24) + (over >> 31);
    let mix = |mask: u32| ((under & mask) * (256 - k) + (over & mask) * k) >> 8 & mask;
    // Red and blue together, then green.
    mix(0xFF00FF) | mix(0x00FF00)
}

impl MazeSaver {
    pub fn new(w: usize, h: usize, s: &Settings, rng: &mut Rng) -> Self {
        let grid = Grid::generate(s.int("maze_size") as usize, rng);
        let mut saver = MazeSaver {
            w,
            h,
            color: vec![0; w * h],
            still: Vec::new(),
            surfaces: [
                Mipmap::new(&textures::wall(), 4),
                Mipmap::new(&textures::floor(), 4),
                Mipmap::new(&textures::ceiling(), 2),
                Mipmap::new(&textures::picture(), 2),
            ],
            sprites: [textures::start_button(), textures::smiley(), textures::opengl(), textures::rat()],
            solids: solids(),
            speed: WALK * s.factor("maze_speed"),
            objects: s.on("maze_objects"),
            camera: Walker::new(0, &grid),
            rat: Walker::new(0, &grid),
            grid,
            phase: Phase::Rise,
            phase_time: 0.0,
            upside_down: false,
            spin: 0.0,
            start: 0,
            finish: 0,
            signs: Vec::new(),
            floating: Vec::new(),
            pictures: Vec::new(),
        };
        saver.new_maze(rng);
        saver.render();
        saver
    }
}

impl Effect for MazeSaver {
    fn update(&mut self, dt: f64, rng: &mut Rng) -> bool {
        let dt = dt as f32;
        self.phase_time += dt;
        self.spin = (self.spin + 2.0 * dt) % TAU;
        if self.objects && self.phase != Phase::Rise {
            self.rat.advance(dt, self.speed / 2.0, &self.grid);
        }
        match self.phase {
            Phase::Rise if self.phase_time >= RISE_SECS => self.phase = Phase::Walk,
            Phase::Walk => {
                let arrived = self.camera.advance(dt, self.speed, &self.grid);
                let ahead = self.grid.neighbour(self.camera.cell, self.camera.dir);
                let close = ahead == Some(self.finish) && self.camera.turn == 0.0 && self.camera.t > 0.6;
                // A fast walker can step past the place to stop.
                if close || (arrived && self.camera.cell == self.finish) {
                    self.phase = Phase::Sink;
                    self.phase_time = 0.0;
                } else if arrived && self.objects {
                    if let Some(i) = self.floating.iter().position(|&(c, _)| c == self.camera.cell) {
                        self.floating.swap_remove(i);
                        self.phase = Phase::Flip;
                        self.phase_time = 0.0;
                    }
                }
            }
            Phase::Flip if self.phase_time >= FLIP_SECS => {
                self.upside_down = !self.upside_down;
                self.phase = Phase::Walk;
            }
            Phase::Sink if self.phase_time >= RISE_SECS => self.new_maze(rng),
            _ => {}
        }
        self.render();
        true
    }

    fn pixels(&self) -> &[u32] {
        &self.color
    }

    fn frame_secs(&self) -> f64 {
        1.0 / 120.0
    }
}

/// Tetrahedron, octahedron, icosahedron and dodecahedron of radius 1.
fn solids() -> [Solid; 4] {
    let tetra = [[1.0, 1.0, 1.0], [1.0, -1.0, -1.0], [-1.0, 1.0, -1.0], [-1.0, -1.0, 1.0]];
    let octa = [[1.0, 0.0, 0.0], [-1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, -1.0, 0.0], [0.0, 0.0, 1.0], [0.0, 0.0, -1.0]];
    let g = (1.0 + 5f32.sqrt()) / 2.0;
    let mut icosa = Vec::new();
    for (a, b) in [(1.0, g), (1.0, -g), (-1.0, g), (-1.0, -g)] {
        icosa.extend([[0.0, a, b], [a, b, 0.0], [b, 0.0, a]]);
    }
    let icosa_faces = triangles(&icosa);
    // Each dodecahedron face surrounds one icosahedron vertex.
    let dodeca = icosa
        .iter()
        .map(|&v| {
            let mut ring: Vec<V3> = icosa_faces
                .iter()
                .filter(|f| f.contains(&normalize(v)))
                .map(|f| normalize(std::array::from_fn(|k| f[0][k] + f[1][k] + f[2][k])))
                .collect();
            for i in 1..ring.len() {
                let near = (i..ring.len()).min_by(|&a, &b| dist2(ring[a], ring[i - 1]).total_cmp(&dist2(ring[b], ring[i - 1])));
                ring.swap(i, near.unwrap());
            }
            ring
        })
        .collect();
    [triangles(&tetra), triangles(&octa), icosa_faces, dodeca]
}

fn dist2(a: V3, b: V3) -> f32 {
    (0..3).map(|k| (a[k] - b[k]).powi(2)).sum()
}

fn normalize(v: V3) -> V3 {
    let l = dist2(v, [0.0; 3]).sqrt();
    v.map(|x| x / l)
}

/// All triangles whose sides are the shortest distance between vertices.
fn triangles(points: &[V3]) -> Solid {
    let p: Vec<V3> = points.iter().map(|&v| normalize(v)).collect();
    let side = p[1..].iter().map(|&q| dist2(p[0], q)).fold(f32::MAX, f32::min);
    let near = |a: usize, b: usize| (dist2(p[a], p[b]) - side).abs() < 0.01;
    let mut out = Vec::new();
    for a in 0..p.len() {
        for b in a + 1..p.len() {
            for c in b + 1..p.len() {
                if near(a, b) && near(b, c) && near(a, c) {
                    out.push(vec![p[a], p[b], p[c]]);
                }
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn solids_have_the_right_faces() {
        let s = solids();
        assert_eq!(s.each_ref().map(|f| f.len()), [4, 8, 20, 12]);
        assert!(s[3].iter().all(|f| f.len() == 5));
    }

    #[test]
    fn camera_always_reaches_the_exit() {
        for seed in 0..20 {
            let mut rng = Rng::new(seed);
            let g = Grid::generate(10, &mut rng);
            let mut w = Walker::new(rng.below(100), &g);
            let mut seen = vec![false; 100];
            for _ in 0..40_000 {
                w.advance(1.0 / 30.0, WALK, &g);
                seen[w.cell] = true;
            }
            assert!(seen.iter().all(|&s| s), "seed {seed}");
        }
    }
}
