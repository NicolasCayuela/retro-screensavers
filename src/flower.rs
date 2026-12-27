//! 3D Flower Box: a spinning shape whose points move between their place on
//! the shape, on a sphere, and beyond, so that it blooms.
//!
//! Shapes, colours and speeds follow the FlowerBox OpenGL sample that
//! Microsoft published with its development kit.

use std::f32::consts::TAU;

use crate::draw::{cross, hue, lit, normalize, rotate, Floater, Stage};
use crate::raster::{pack, Vertex};
use crate::rng::Rng;
use crate::settings::Settings;
use crate::{Area, Effect};

type V3 = [f32; 3];

const DETAIL: usize = 10;
/// Animation steps per second, measured on a recording.
const STEPS: f32 = 20.0;
/// Change of the bloom factor per step.
const BLOOM: f32 = 0.05;
const CAMERA: f32 = 3.5;

/// A side of the shape: its points and triangles between them.
struct Side {
    points: Vec<V3>,
    triangles: Vec<[usize; 3]>,
}

struct Model {
    sides: Vec<Side>,
    /// Range of the bloom factor, and the size at which nothing moves.
    low: f32,
    high: f32,
    scale: f32,
}

fn at(base: V3, x_axis: V3, y_axis: V3, x: f32, y: f32) -> V3 {
    std::array::from_fn(|k| base[k] + x_axis[k] * x + y_axis[k] * y)
}

/// Grid of `rows` by `cols` cells over `point(row, col)`.
fn grid(rows: usize, cols: usize, point: impl Fn(usize, usize) -> V3) -> Side {
    let points = (0..=rows).flat_map(|r| (0..=cols).map(move |c| (r, c))).map(|(r, c)| point(r, c)).collect();
    let mut triangles = Vec::new();
    for r in 0..rows {
        for c in 0..cols {
            let i = r * (cols + 1) + c;
            triangles.push([i, i + cols + 1, i + 1]);
            triangles.push([i + 1, i + cols + 1, i + cols + 2]);
        }
    }
    Side { points, triangles }
}

/// Triangular side between three corners.
fn triangle(a: V3, b: V3, c: V3) -> Side {
    let n = DETAIL;
    let edge = |p: V3, q: V3| std::array::from_fn(|k| (q[k] - p[k]) / n as f32);
    let (ab, ac): (V3, V3) = (edge(a, b), edge(a, c));
    let mut points = Vec::new();
    let mut triangles = Vec::new();
    for row in 0..=n {
        let start = points.len();
        let len = n - row;
        for i in 0..=len {
            points.push(at(a, ab, ac, i as f32, row as f32));
        }
        for i in 0..len {
            triangles.push([start + i, start + i + 1, start + len + 1 + i]);
            if i + 1 < len {
                triangles.push([start + i + 1, start + len + 2 + i, start + len + 1 + i]);
            }
        }
    }
    Side { points, triangles }
}

fn model(shape: i32) -> Model {
    let n = DETAIL as f32;
    match shape {
        0 => {
            let sides = (0..6)
                .map(|i| {
                    let (axis, sign) = (i / 2, if i % 2 == 0 { 0.5 } else { -0.5 });
                    grid(DETAIL, DETAIL, |r, c| {
                        let mut p = [0.0; 3];
                        p[axis] = sign;
                        p[(axis + 1) % 3] = r as f32 / n - 0.5;
                        p[(axis + 2) % 3] = c as f32 / n - 0.5;
                        p
                    })
                })
                .collect();
            Model { sides, low: -1.1, high: 5.1, scale: 2.0 }
        }
        1 => {
            let r3 = 3f32.sqrt();
            let base = -r3 / 8.0;
            let p = [[-0.5, base, r3 / 6.0], [0.5, base, r3 / 6.0], [0.0, base, -r3 / 3.0], [0.0, base + r3 / 2.0, 0.0]];
            let sides = [[0, 1, 3], [1, 2, 3], [2, 0, 3], [0, 2, 1]].map(|[a, b, c]| triangle(p[a], p[b], p[c])).into();
            Model { sides, low: -1.1, high: 5.2, scale: 3.75 }
        }
        2 => {
            let ring = [[-0.5, 0.0, 0.5], [0.5, 0.0, 0.5], [0.5, 0.0, -0.5], [-0.5, 0.0, -0.5]];
            let sides = (0..8)
                .map(|i| triangle(ring[i / 2], ring[(i / 2 + 1) % 4], [0.0, if i % 2 == 0 { 0.5 } else { -0.5 }, 0.0]))
                .collect();
            Model { sides, low: -1.1, high: 5.2, scale: 3.0 }
        }
        3 => {
            let side = grid(DETAIL * 2, DETAIL, |r, c| {
                let (s, co) = (TAU * r as f32 / (2.0 * n)).sin_cos();
                [co * 0.5, c as f32 / n - 0.5, s * 0.5]
            });
            Model { sides: vec![side], low: -2.5, high: 8.5, scale: 2.1 }
        }
        _ => {
            // A coil of two turns that narrows towards the top.
            let turns = 4 * DETAIL;
            let side = grid(turns, DETAIL, |r, c| {
                let along = r as f32 / turns as f32;
                let (s, co) = (2.0 * TAU * along).sin_cos();
                let (ts, tc) = (TAU * c as f32 / n).sin_cos();
                let radius = 0.5 - along * 0.2 + tc * 0.1;
                [co * radius, along - 0.5 + ts * 0.1, s * radius]
            });
            Model { sides: vec![side], low: -2.2, high: 0.2, scale: 1.0 }
        }
    }
}

pub struct Flower {
    stage: Stage,
    model: Model,
    floater: Floater,
    size: f32,
    spin: V3,
    bloom: f32,
    opening: bool,
    speed: f32,
    cycle: bool,
    hue: f32,
}

impl Flower {
    pub fn new(w: usize, h: usize, s: &Settings, rng: &mut Rng) -> Self {
        // 1 fills the shorter side.
        let part = s.factor("flower_size");
        let size = w.min(h) as f32 * part * (1.8 - 0.8 * part);
        let speed = s.factor("flower_speed");
        let range = [w as f32 - size, h as f32 - size];
        let mut flower = Flower {
            stage: Stage::new(w, h),
            model: model(s.int("flower_shape")),
            floater: Floater::new(range, size * 0.15 * speed, rng),
            size,
            spin: [0.0; 3],
            bloom: 0.0,
            opening: true,
            speed,
            cycle: s.on("flower_cycle"),
            hue: 0.0,
        };
        flower.render();
        flower
    }

    fn render(&mut self) {
        let center = self.floater.pos.map(|p| p + self.size / 2.0);
        // 45 degree field of view over the size of the object's square.
        let focal = self.size / 2.0 / (TAU / 16.0).tan();
        self.stage.begin(center, focal);

        let mut triangles = Vec::new();
        let count = self.model.sides.len();
        for (i, side) in self.model.sides.iter().enumerate() {
            let place = |p: &V3| {
                let d = p.iter().map(|v| v * v).sum::<f32>().sqrt().max(0.01) * self.model.scale;
                let k = 1.0 + (1.0 - d) / d * self.bloom;
                rotate(p.map(|v| v * k), self.spin)
            };
            let points: Vec<V3> = side.points.iter().map(place).collect();
            let mut normals = vec![[0.0; 3]; points.len()];
            for t in &side.triangles {
                let edge = |a: usize, b: usize| -> V3 { std::array::from_fn(|k| points[t[b]][k] - points[t[a]][k]) };
                let n = cross(edge(0, 1), edge(0, 2));
                for &v in t {
                    normals[v] = std::array::from_fn(|k| normals[v][k] + n[k]);
                }
            }
            // Red, green, blue, magenta, cyan, yellow, then two pale ones.
            const HUES: [f32; 6] = [0.0, 1.0 / 3.0, 2.0 / 3.0, 5.0 / 6.0, 0.5, 1.0 / 6.0];
            let color = if self.cycle {
                hue(self.hue + i as f32 / count as f32, 1.0)
            } else {
                HUES.get(i).map_or(if i == 6 { [0.5, 0.5, 1.0] } else { [1.0, 0.5, 0.5] }, |&h| hue(h, 1.0))
            };
            let vertices: Vec<Vertex> = points
                .iter()
                .zip(&normals)
                .map(|(p, n)| Vertex { pos: [p[0], p[1], CAMERA - p[2]], attr: lit(normalize(*n), color, 0.5) })
                .collect();
            triangles.extend(side.triangles.iter().map(|t| t.map(|v| vertices[v])));
        }
        self.stage.draw(&triangles, |c| Some(pack(c)));
    }
}

impl Effect for Flower {
    fn update(&mut self, dt: f64, rng: &mut Rng) -> bool {
        let dt = dt as f32;
        let steps = STEPS * self.speed * dt;
        self.spin[0] = (self.spin[0] + (3.0 * steps).to_radians()) % TAU;
        self.spin[1] = (self.spin[1] + (2.0 * steps).to_radians()) % TAU;
        self.bloom += steps * BLOOM * if self.opening { 1.0 } else { -1.0 };
        if self.bloom > self.model.high {
            self.opening = false;
        } else if self.bloom < self.model.low {
            self.opening = true;
        }
        self.hue = (self.hue + steps * 1.25 / 360.0).fract();
        let range = [self.stage.canvas.w as f32 - self.size, self.stage.canvas.h as f32 - self.size];
        self.floater.advance(dt, range, rng);
        self.render();
        true
    }

    fn pixels(&self) -> &[u32] {
        &self.stage.canvas.color
    }

    fn dirty(&self) -> Option<&[Area]> {
        Some(&self.stage.canvas.dirty)
    }
}
