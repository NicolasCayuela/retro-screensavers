//! 3D Flying Objects: a waving flag, ribbons and other moving surfaces that
//! bounce around the screen. Speeds were measured on a recording; the
//! picture on the flag is an original one.

use std::f32::consts::TAU;

use crate::draw::{cross, hue, lit, normalize, rotate, Floater, Stage};
use crate::raster::{pack, Vertex};
use crate::rng::Rng;
use crate::settings::Settings;
use crate::textures::{self, Texture};
use crate::{Area, Effect};

type V3 = [f32; 3];

const CAMERA: f32 = 4.0;
/// The flag flies freely, then stops in the middle, for this many seconds.
const FREE: f32 = 7.0;
const HOLD: f32 = 6.5;
/// Seconds to get to the middle and back.
const GLIDE: f32 = 1.0;

const FLAG: i32 = 0;
const RIBBON: i32 = 1;
const RIBBONS: i32 = 2;
const TWIST: i32 = 3;
const SPLASH: i32 = 4;

pub struct Flying {
    stage: Stage,
    style: i32,
    flag: Texture,
    floater: Floater,
    size: f32,
    speed: f32,
    time: f64,
}

/// Triangles over a grid of points, lit by the slope of the surface.
fn surface(
    [cols, rows]: [usize; 2],
    point: impl Fn(f32, f32) -> V3,
    vertex: impl Fn(V3, V3, f32, f32) -> Vertex,
    out: &mut Vec<[Vertex; 3]>,
) {
    let at = |c: usize, r: usize| (c as f32 / cols as f32, r as f32 / rows as f32);
    let points: Vec<V3> =
        (0..=rows).flat_map(|r| (0..=cols).map(move |c| at(c, r))).map(|(u, v)| point(u, v)).collect();
    let get = |c: usize, r: usize| points[r * (cols + 1) + c];
    let sub = |a: V3, b: V3| -> V3 { std::array::from_fn(|k| a[k] - b[k]) };
    let vertices: Vec<Vertex> = (0..points.len())
        .map(|i| {
            let (c, r) = (i % (cols + 1), i / (cols + 1));
            let along = sub(get((c + 1).min(cols), r), get(c.saturating_sub(1), r));
            let down = sub(get(c, (r + 1).min(rows)), get(c, r.saturating_sub(1)));
            let (u, v) = at(c, r);
            vertex(points[i], normalize(cross(along, down)), u, v)
        })
        .collect();
    for r in 0..rows {
        for c in 0..cols {
            let i = r * (cols + 1) + c;
            let quad = [i, i + 1, i + cols + 2, i + cols + 1].map(|i| vertices[i]);
            out.extend([[quad[0], quad[1], quad[2]], [quad[0], quad[2], quad[3]]]);
        }
    }
}

fn wave(t: f32) -> f32 {
    (t * TAU).sin()
}

/// Whole turns removed from a time that runs for days.
fn turns(t: f64) -> f32 {
    t.fract() as f32
}

fn slow(t: f64) -> f32 {
    wave(turns(t))
}

/// Radians, for the same reason.
fn angle(t: f64) -> f32 {
    (t % std::f64::consts::TAU) as f32
}

/// Half the space an object needs, in units of its height.
fn reach(style: i32) -> [f32; 2] {
    match style {
        FLAG => [0.85, 0.72],
        SPLASH => [1.2, 1.6],
        _ => [1.0, 1.0],
    }
}

impl Flying {
    pub fn new(w: usize, h: usize, s: &Settings, rng: &mut Rng) -> Self {
        let speed = s.factor("flying_speed");
        let style = s.int("flying_style");
        let [x, y] = reach(style);
        let size = (h as f32 * s.factor("flying_size")).min(w as f32 / 2.0 / x).min(h as f32 / 2.0 / y);
        let mut flying = Flying {
            stage: Stage::new(w, h),
            style,
            flag: textures::landscape(),
            floater: Floater::new([0.0; 2], 0.0, rng),
            size,
            speed,
            time: 0.0,
        };
        flying.floater = Floater::new(flying.range(), w as f32 * 0.075 * speed, rng);
        flying.render();
        flying
    }

    fn range(&self) -> [f32; 2] {
        let (reach, c) = (reach(self.style), &self.stage.canvas);
        [c.w as f32 - 2.0 * self.size * reach[0], c.h as f32 - 2.0 * self.size * reach[1]]
    }

    /// 0 while flying freely, 1 while held in the middle.
    fn held(&self) -> f32 {
        if self.style != FLAG {
            return 0.0;
        }
        let t = (self.time % (FREE + HOLD) as f64) as f32;
        let k = (((t - FREE) / GLIDE).min((FREE + HOLD - t) / GLIDE)).clamp(0.0, 1.0);
        k * k * (3.0 - 2.0 * k)
    }

    fn render(&mut self) {
        let (range, reach, held) = (self.range(), reach(self.style), self.held());
        let middle = [self.stage.canvas.w as f32 / 2.0, self.stage.canvas.h as f32 / 2.0];
        let center = std::array::from_fn(|k| {
            let free = if range[k] > 0.0 { self.floater.pos[k] + reach[k] * self.size } else { middle[k] };
            free + (middle[k] - free) * held
        });
        self.stage.begin(center, self.size * CAMERA);

        let t = self.time;
        let mut out = Vec::new();
        // Colours are the attributes, except for the flag: place and light.
        match self.style {
            FLAG => {
                let turn = [0.12 * slow(t * 0.4), 0.65 * slow(t * 0.95) * (1.0 - 0.5 * held), 0.0];
                let flow = turns(t * 1.1);
                let point = |u: f32, v: f32| {
                    let swell = 0.25 + 0.75 * u;
                    [
                        (u - 0.5) * 1.3,
                        0.5 - v + 0.05 * swell * wave(u - flow),
                        0.11 * swell * wave(u * 1.2 - flow + v * 0.15),
                    ]
                };
                let vertex = |p, n, u, v| {
                    let light = lit(rotate(n, turn), [1.0; 3], 0.0)[0];
                    let p = rotate(p, turn);
                    Vertex { pos: [p[0], p[1], CAMERA - p[2]], attr: [u, v, light] }
                };
                surface([20, 8], point, vertex, &mut out);
            }
            RIBBON => ribbon(t, 0.0, 0.0, &mut out),
            RIBBONS => {
                ribbon(t, 0.42, 0.0, &mut out);
                ribbon(t, -0.42, 0.5, &mut out);
            }
            TWIST => twist(t, &mut out),
            SPLASH => splash(t, &mut out),
            _ => explode(t, &mut out),
        }
        if self.style == FLAG {
            let flag = &self.flag;
            self.stage.draw(&out, |[u, v, light]| {
                let c = flag.sample(u.clamp(0.004, 0.996), v.clamp(0.004, 0.996));
                let k = (light.clamp(0.0, 1.0) * 256.0) as u32;
                Some(((c & 0xFF00FF) * k >> 8 & 0xFF00FF) | ((c & 0xFF00) * k >> 8 & 0xFF00))
            });
        } else {
            self.stage.draw(&out, |c| Some(pack(c)));
        }
    }
}

/// A short strip that rolls up and flattens again while it turns around a
/// point `away` from its middle.
fn ribbon(t: f64, away: f32, shift: f32, out: &mut Vec<[Vertex; 3]>) {
    const LONG: f32 = 1.1;
    const WIDE: f32 = 0.7;
    let turn = [angle(t * 1.7), angle(t * 1.1), angle(t * 0.6)];
    // Never quite flat, where the formula below would divide by zero.
    let bend = 1.9 + 1.7 * wave(turns(t / 3.7) + shift * 0.6);
    let point = |u: f32, v: f32| {
        let (s, c) = ((u - 0.5) * LONG * bend).sin_cos();
        let p = [s / bend, away + (1.0 - c) / bend, (v - 0.5) * WIDE];
        rotate(p, [0.0, shift * TAU / 4.0, 0.0])
    };
    let color = hue(turns(t / 20.0) + 1.0 / 3.0 + shift * 0.7, 1.0);
    // Seen from the side, a strip stays visible.
    let shade = |n| {
        let c = lit(n, color, 0.6);
        std::array::from_fn(|k| c[k].max(color[k] * 0.35))
    };
    let vertex = |p, n, _, _| {
        let p = rotate(p, turn);
        Vertex { pos: [p[0], p[1], CAMERA - p[2]], attr: shade(rotate(n, turn)) }
    };
    surface([24, 2], point, vertex, out);
}

/// A yellow ring of tube that stretches and folds into a figure of eight.
fn twist(t: f64, out: &mut Vec<[Vertex; 3]>) {
    const TUBE: f32 = 0.13;
    let turn = [angle(t * 0.9), angle(t * 1.3), angle(t * 0.5)];
    let long = 0.72 + 0.2 * slow(t / 4.7);
    let fold = 1.6 * slow(t / 3.9);
    let point = |u: f32, v: f32| {
        // Middle of the tube, and the direction across the ring there.
        let middle = |u: f32| {
            let (s, c) = (TAU * u).sin_cos();
            let (fs, fc) = (fold * c).sin_cos();
            ([c * long, s * fc * 0.52, s * fs * 0.52], [0.0, -fs, fc])
        };
        let (at, across) = middle(u);
        let (a, b) = (middle(u - 0.002).0, middle(u + 0.002).0);
        let side = normalize(cross(std::array::from_fn(|k| b[k] - a[k]), across));
        let up = normalize(cross(side, std::array::from_fn(|k| b[k] - a[k])));
        let (s, c) = (TAU * v).sin_cos();
        std::array::from_fn(|k| at[k] + TUBE * (side[k] * c + up[k] * s))
    };
    let vertex = |p, n, _, _| {
        let p = rotate(p, turn);
        Vertex { pos: [p[0], p[1], CAMERA - p[2]], attr: lit(rotate(n, turn), [0.95, 0.88, 0.0], 0.4) }
    };
    surface([64, 10], point, vertex, out);
}

/// A round basin that rocks while drops fall into it and make waves.
fn splash(t: f64, out: &mut Vec<[Vertex; 3]>) {
    const EDGE: f32 = 1.0;
    const DEEP: f32 = 0.5;
    /// Seconds from one drop to the next.
    const DROP: f32 = 1.1;
    let fall = turns(t / DROP as f64);
    let turn = [0.62 + 0.15 * slow(t / 5.3), 0.0, 0.68 * slow(t / 2.2)];
    let place = |p: V3| {
        let p = rotate(p, turn);
        [p[0], p[1], CAMERA - p[2]]
    };
    // The basin stands on the y axis.
    let height = |r: f32| {
        let since = fall * DROP;
        let front = (1.0 - ((r - since * 1.1).max(0.0) * 4.0)).clamp(0.0, 1.0);
        let old = 0.03 * (r * 15.0 - (since + DROP) * 14.0).cos();
        let new = 0.11 * (1.0 - fall * 0.7) * (r * 15.0 - since * 14.0).cos();
        (old * (1.0 - front) + new * front) * (1.0 - r / EDGE)
    };
    let round = |u: f32, r: f32, y: f32| {
        let (s, c) = (TAU * u).sin_cos();
        [c * r, y, s * r]
    };
    let top = |p, n, _, _| Vertex { pos: place(p), attr: lit(rotate(n, turn), [0.30, 0.08, 0.95], 0.6) };
    surface([32, 20], |u, v| round(u, v * EDGE, height(v * EDGE) + DEEP / 2.0), top, out);
    let side = |p, n, _, _| Vertex { pos: place(p), attr: lit(rotate(n, turn), [0.02, 0.05, 1.0], 0.1) };
    surface([32, 1], |u, v| round(u, EDGE, DEEP * (0.5 - v)), side, out);
    // The drop, pointed at the top.
    let y = DEEP / 2.0 + 1.15 * (1.0 - fall * fall);
    let bead = |u: f32, v: f32| {
        let (s, c) = (std::f32::consts::PI * v).sin_cos();
        round(u, 0.09 * s * (0.55 + 0.45 * v), y + 0.13 * c)
    };
    surface([8, 6], bead, |p, _, _, _| Vertex { pos: place(p), attr: [1.0; 3] }, out);
}

/// A red ball whose pieces fly apart, tumble and come back together.
fn explode(t: f64, out: &mut Vec<[Vertex; 3]>) {
    const ROWS: usize = 10;
    const COLS: usize = 18;
    const RADIUS: f32 = 0.5;
    /// Rest, then out and back, in seconds.
    const REST: f32 = 0.4;
    const FLIGHT: f32 = 3.6;
    let time = ((t % (REST + FLIGHT) as f64) as f32 - REST).max(0.0) / FLIGHT;
    // Like something thrown up: fast at first, slow at the far end.
    let away = 4.0 * time * (1.0 - time) * 2.5;
    let turn = [0.35, angle(t * 0.6), 0.15];
    let on_ball = |c: usize, r: usize| {
        let (s, co) = (std::f32::consts::PI * r as f32 / ROWS as f32).sin_cos();
        let (ls, lc) = (TAU * c as f32 / COLS as f32).sin_cos();
        [s * lc * RADIUS, co * RADIUS, s * ls * RADIUS]
    };
    for r in 0..ROWS {
        for c in 0..COLS {
            let quad = [on_ball(c, r), on_ball(c + 1, r), on_ball(c + 1, r + 1), on_ball(c, r + 1)];
            let middle: V3 = std::array::from_fn(|k| quad.iter().map(|p| p[k]).sum::<f32>() / 4.0);
            // Whole turns, so that the pieces fit again.
            let whole = |n: usize| TAU * time * (1 + n % 3) as f32;
            let tumble = [whole(r + 2 * c), whole(3 * r + c), 0.0];
            let at = |p: V3| {
                let own = rotate(std::array::from_fn(|k| p[k] - middle[k]), tumble);
                rotate(std::array::from_fn(|k| own[k] + middle[k] * (1.0 + away)), turn)
            };
            let vertices = quad.map(|p| {
                let normal = rotate(rotate(normalize(p), tumble), turn);
                let q = at(p);
                Vertex { pos: [q[0], q[1], CAMERA * 2.0 - q[2]], attr: lit(normal, [1.0, 0.08, 0.03], 0.6) }
            });
            out.extend([[vertices[0], vertices[1], vertices[2]], [vertices[0], vertices[2], vertices[3]]]);
        }
    }
}

impl Effect for Flying {
    fn update(&mut self, dt: f64, rng: &mut Rng) -> bool {
        self.time += dt * self.speed as f64;
        let dt = dt as f32;
        if self.held() == 0.0 {
            let range = self.range();
            self.floater.advance(dt, range, rng);
        }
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
