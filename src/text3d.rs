//! 3D Text: extruded letters that spin or swing. Motions follow the Text3D
//! OpenGL sample that Microsoft published with its development kit; the
//! default spin was measured on a recording.

use std::f32::consts::TAU;

use windows::core::PCWSTR;
use windows::Win32::Globalization::{GetTimeFormatEx, TIME_FORMAT_FLAGS};

use crate::draw::{hue, lit, normalize, rotate, Floater, Stage};
use crate::glyphs;
use crate::raster::{pack, Vertex};
use crate::rng::Rng;
use crate::settings::Settings;
use crate::{Area, Effect};

const FACE: &str = "Tahoma";
/// Thickness of letters that are 1 unit high.
const DEPTH: f32 = 0.25;
/// Degrees per second.
const SPIN: f32 = 72.0;
/// Seconds for one swing.
const SWING: f32 = 4.0;
/// Camera distance in radii of the object.
const CAMERA: f32 = 3.0;

/// Outlines centred on the origin, and the picture of the front.
struct Letters {
    outlines: Vec<Vec<[f32; 2]>>,
    half: [f32; 2],
    mask: Vec<bool>,
    mask_size: [usize; 2],
}

impl Letters {
    /// `detail` is the size of the front picture in pixels per unit.
    fn new(text: &str, detail: f32) -> Self {
        let mut outlines = glyphs::outlines(text, FACE, 700);
        // The size must not depend on which digits a clock shows.
        let widest: String = text.chars().map(|c| if c.is_ascii_digit() { '0' } else { c }).collect();
        let frame = if widest == text { Vec::new() } else { glyphs::outlines(&widest, FACE, 700) };
        let points = || if frame.is_empty() { &outlines } else { &frame }.iter().flatten();
        let [low, high] = [f32::min as fn(f32, f32) -> f32, f32::max]
            .map(|pick| [0, 1].map(|k| points().map(|p| p[k]).reduce(pick).unwrap_or(0.0)));
        let half = [0, 1].map(|k| ((high[k] - low[k]) / 2.0).max(0.01));
        for p in outlines.iter_mut().flatten() {
            *p = [0, 1].map(|k| p[k] - low[k] - half[k]);
        }
        let mask_size = half.map(|v| (v * 2.0 * detail).ceil() as usize + 1);
        let mask = fill(&outlines, half, mask_size, detail);
        Letters { outlines, half, mask, mask_size }
    }

    fn radius(&self) -> f32 {
        self.half[0].hypot(self.half[1]).hypot(DEPTH / 2.0)
    }
}

/// Scan conversion with the winding rule that fonts use. Row 0 is the top.
fn fill(outlines: &[Vec<[f32; 2]>], half: [f32; 2], [w, h]: [usize; 2], detail: f32) -> Vec<bool> {
    let mut mask = vec![false; w * h];
    let mut crossings: Vec<Vec<(f32, i32)>> = vec![Vec::new(); h];
    for line in outlines {
        for i in 0..line.len() {
            // To mask pixels.
            let [a, b] = [line[i], line[(i + 1) % line.len()]]
                .map(|p| [(p[0] + half[0]) * detail, (half[1] - p[1]) * detail]);
            let (top, bottom, way) = if a[1] < b[1] { (a, b, 1) } else { (b, a, -1) };
            let first = (top[1] - 0.5).ceil().max(0.0) as usize;
            let last = ((bottom[1] - 0.5).ceil().max(0.0) as usize).min(h);
            for y in first..last {
                let t = (y as f32 + 0.5 - top[1]) / (bottom[1] - top[1]);
                crossings[y].push((top[0] + (bottom[0] - top[0]) * t, way));
            }
        }
    }
    for (y, row) in crossings.iter_mut().enumerate() {
        row.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut winding = 0;
        for pair in 0..row.len().saturating_sub(1) {
            winding += row[pair].1;
            if winding != 0 {
                let [x0, x1] = [row[pair].0, row[pair + 1].0].map(|x| ((x - 0.5).ceil().max(0.0) as usize).min(w));
                mask[y * w + x0..y * w + x1].fill(true);
            }
        }
    }
    mask
}

pub struct Text3d {
    stage: Stage,
    letters: Letters,
    floater: Floater,
    /// Pixels across the space the text turns in, as chosen and as it fits.
    chosen: f32,
    size: f32,
    clock: bool,
    shown: String,
    motion: i32,
    color: i32,
    /// Largest angle around each axis, and swings per `SWING`.
    swing: [f32; 3],
    pace: [f32; 3],
    speed: f32,
    /// `f64`, since it runs for days.
    time: f64,
}

/// The time the way Windows shows it to this user.
fn clock_text() -> String {
    let mut text = [0; 100];
    let n = unsafe { GetTimeFormatEx(PCWSTR::null(), TIME_FORMAT_FLAGS(0), None, None, Some(&mut text)) };
    String::from_utf16_lossy(&text[..(n.max(1) - 1) as usize])
}

impl Text3d {
    pub fn new(w: usize, h: usize, s: &Settings, rng: &mut Rng) -> Self {
        let size = (w + h) as f32 / 2.0 * s.factor("text3d_size");
        let clock = s.int("text3d_clock") == 1;
        let shown = if clock { clock_text() } else { s.words("text3d_text") };
        let motion = s.int("text3d_motion");
        let mut angle = |low: f32, high: f32| (low + (high - low) * rng.unit()).to_radians();
        let swing = match motion {
            1 => [0.0, angle(63.0, 88.0), 0.0],
            2 => [0.0, angle(40.0, 80.0), angle(40.0, 55.0)],
            _ => [0; 3].map(|_| angle(45.0, 89.0)),
        };
        let mut text = Text3d {
            stage: Stage::new(w, h),
            letters: Letters::new("", 1.0),
            floater: Floater::new([0.0; 2], 0.0, rng),
            chosen: size,
            size,
            clock,
            shown,
            motion,
            color: s.int("text3d_color"),
            swing,
            pace: [1.31, 1.0, 0.77],
            speed: s.factor("text3d_speed"),
            time: 0.0,
        };
        text.build();
        text.floater = Floater::new(text.range(), text.size * 0.15 * text.speed, rng);
        text.render();
        text
    }

    fn build(&mut self) {
        // One mask pixel per screen pixel when seen from the front.
        self.letters = Letters::new(&self.shown, 1.0);
        self.size = self.chosen;
        let (reach, c) = (self.reach(), &self.stage.canvas);
        // Letters that swing towards the viewer look a little larger.
        self.size *= (c.w as f32 / (2.12 * reach[0])).min(c.h as f32 / (2.0 * reach[1])).min(1.0);
        let detail = self.size / 2.0 / self.letters.radius();
        self.letters = Letters::new(&self.shown, detail.clamp(8.0, 600.0));
    }

    /// Half the space needed on screen.
    fn reach(&self) -> [f32; 2] {
        let per_unit = self.size / 2.0 / self.letters.radius();
        let near = CAMERA / (CAMERA - 1.0);
        let upright = self.motion < 2;
        [self.size / 2.0, if upright { self.letters.half[1] * per_unit * near } else { self.size / 2.0 }]
    }

    fn range(&self) -> [f32; 2] {
        let (reach, c) = (self.reach(), &self.stage.canvas);
        [c.w as f32 - 2.0 * reach[0], c.h as f32 - 2.0 * reach[1]]
    }

    fn render(&mut self) {
        let (w, h) = (self.stage.canvas.w as f32, self.stage.canvas.h as f32);
        let (reach, range) = (self.reach(), self.range());
        // The spinning text of Windows XP stays in the middle.
        let center = if self.motion == 0 {
            [w / 2.0, h / 2.0]
        } else {
            [0, 1].map(|k| if range[k] > 0.0 { self.floater.pos[k] + reach[k] } else { [w, h][k] / 2.0 })
        };
        let radius = self.letters.radius();
        let far = CAMERA * radius;
        self.stage.begin(center, self.size / 2.0 / radius * far);

        let angles = if self.motion == 0 {
            [0.0, -((self.time * SPIN as f64 % 360.0) as f32).to_radians(), 0.0]
        } else {
            std::array::from_fn(|k| {
                let turns = (self.time / SWING as f64 * self.pace[k] as f64).fract() as f32;
                self.swing[k] * (turns * TAU + k as f32).sin()
            })
        };
        let color = match self.color {
            0 => [0.78, 0.78, 0.80],
            1 => [0.95, 0.70, 0.18],
            2 => [0.25, 0.45, 1.0],
            _ => hue((self.time / 20.0).fract() as f32, 1.0),
        };
        let turn = |p: [f32; 3]| {
            let p = rotate(p, angles);
            [p[0], p[1], far - p[2]]
        };

        // Attributes: position in the mask, or -1 for the sides; diffuse and
        // reflected light.
        let light = |normal: [f32; 3]| {
            let n = normalize(rotate(normal, angles));
            let [diffuse, both, _] = lit(n, [0.6, 0.6, 0.0], 0.0);
            (diffuse.max(both) / 0.6, lit(n, [0.0; 3], 0.45)[0])
        };
        let mut triangles = Vec::new();
        let (half, z) = (self.letters.half, DEPTH / 2.0);
        for side in [1.0f32, -1.0] {
            let (d, s) = light([0.0, 0.0, side]);
            // Mask columns in the whole part, diffuse light in the fraction.
            let corner = |x: f32, y: f32| Vertex {
                pos: turn([x * half[0], y * half[1], side * z]),
                attr: [(x + 1.0) / 2.0, (1.0 - y) / 2.0, d.min(0.99) + (s * 64.0).round()],
            };
            let c = [corner(-1.0, -1.0), corner(1.0, -1.0), corner(1.0, 1.0), corner(-1.0, 1.0)];
            triangles.extend([[c[0], c[1], c[2]], [c[0], c[2], c[3]]]);
        }
        for line in &self.letters.outlines {
            for i in 0..line.len() {
                let (a, b) = (line[i], line[(i + 1) % line.len()]);
                let normal = [b[1] - a[1], a[0] - b[0], 0.0];
                if normal[0].abs() + normal[1].abs() < 1e-6 {
                    continue;
                }
                let (d, s) = light(normal);
                let corner = |p: [f32; 2], z: f32| Vertex { pos: turn([p[0], p[1], z]), attr: [-1.0, d, s] };
                let c = [corner(a, z), corner(b, z), corner(b, -z), corner(a, -z)];
                triangles.extend([[c[0], c[1], c[2]], [c[0], c[2], c[3]]]);
            }
        }
        let (mask, [mw, mh]) = (&self.letters.mask, self.letters.mask_size);
        let shade = |d: f32, s: f32| Some(pack(color.map(|c| (c * d + s).min(1.0))));
        self.stage.draw(&triangles, |[u, v, l]| {
            if u < -0.5 {
                return shade(v, l);
            }
            let (x, y) = ((u * mw as f32) as usize, (v * mh as f32) as usize);
            if x >= mw || y >= mh || !mask[y * mw + x] {
                return None;
            }
            shade(l.fract(), l.floor() / 64.0)
        });
    }
}

impl Effect for Text3d {
    fn update(&mut self, dt: f64, rng: &mut Rng) -> bool {
        self.time += dt * self.speed as f64;
        let dt = dt as f32;
        if self.clock {
            let now = clock_text();
            if now != self.shown {
                self.shown = now;
                self.build();
            }
        }
        let range = self.range();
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
