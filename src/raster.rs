//! Minimal triangle rasteriser: near clipping and perspective-correct
//! interpolation of three attributes per vertex. Callers decide visibility.

/// View-space position (x right, y up, z forward) and three attributes.
#[derive(Clone, Copy)]
pub struct Vertex {
    pub pos: [f32; 3],
    pub attr: [f32; 3],
}

pub const NEAR: f32 = 0.02;

pub struct Frame<'a> {
    pub width: usize,
    pub height: usize,
    pub color: &'a mut [u32],
}

impl Frame<'_> {
    /// Draws one triangle with a 90 degree vertical field of view.
    /// `visible` gets the pixel and its `1 / z`; `shade` gets the attributes
    /// and the current colour.
    pub fn triangle(
        &mut self,
        tri: &[Vertex; 3],
        visible: &mut impl FnMut(usize, usize, f32) -> bool,
        shade: &impl Fn([f32; 3], u32) -> u32,
    ) {
        self.triangle_cut(tri, visible, &mut |_, _, _| {}, &|a, under| Some(shade(a, under)));
    }

    /// Like `triangle`, but `shade` may return `None` for a hole. `drawn` is
    /// told about every pixel that was not.
    pub fn triangle_cut(
        &mut self,
        tri: &[Vertex; 3],
        visible: &mut impl FnMut(usize, usize, f32) -> bool,
        drawn: &mut impl FnMut(usize, usize, f32),
        shade: &impl Fn([f32; 3], u32) -> Option<u32>,
    ) {
        // Clip against the near plane: 3 vertices become 0, 3 or 4.
        let mut poly = [tri[0]; 4];
        let mut n = 0;
        for i in 0..3 {
            let (a, b) = (tri[i], tri[(i + 1) % 3]);
            let (ina, inb) = (a.pos[2] >= NEAR, b.pos[2] >= NEAR);
            if ina {
                poly[n] = a;
                n += 1;
            }
            if ina != inb {
                let t = (NEAR - a.pos[2]) / (b.pos[2] - a.pos[2]);
                let mix = |p: [f32; 3], q: [f32; 3]| std::array::from_fn(|k| p[k] + (q[k] - p[k]) * t);
                poly[n] = Vertex { pos: mix(a.pos, b.pos), attr: mix(a.attr, b.attr) };
                n += 1;
            }
        }
        for i in 2..n {
            self.fill([poly[0], poly[i - 1], poly[i]], visible, drawn, shade);
        }
    }

    fn fill(
        &mut self,
        tri: [Vertex; 3],
        visible: &mut impl FnMut(usize, usize, f32) -> bool,
        drawn: &mut impl FnMut(usize, usize, f32),
        shade: &impl Fn([f32; 3], u32) -> Option<u32>,
    ) {
        let (hw, hh) = (self.width as f32 / 2.0, self.height as f32 / 2.0);
        // Screen x, y, then 1/z and attributes/z, all linear on screen.
        let p: [[f32; 6]; 3] = tri.map(|v| {
            let iz = 1.0 / v.pos[2];
            let [a, b, c] = v.attr;
            [hw + hh * v.pos[0] * iz, hh - hh * v.pos[1] * iz, iz, a * iz, b * iz, c * iz]
        });
        let (e1, e2) = ([p[1][0] - p[0][0], p[1][1] - p[0][1]], [p[2][0] - p[0][0], p[2][1] - p[0][1]]);
        let area = e1[0] * e2[1] - e1[1] * e2[0];
        if area.abs() < 1e-6 {
            return;
        }
        // Screen-space gradients of the four interpolated values.
        let d = |k: usize| (p[1][k + 2] - p[0][k + 2], p[2][k + 2] - p[0][k + 2]);
        let dx: [f32; 4] = std::array::from_fn(|k| (d(k).0 * e2[1] - d(k).1 * e1[1]) / area);
        let dy: [f32; 4] = std::array::from_fn(|k| (d(k).1 * e1[0] - d(k).0 * e2[0]) / area);

        // From top to bottom: one long side, and two short ones opposite it.
        let mut by_y = p.map(|v| [v[0], v[1]]);
        by_y.sort_unstable_by(|a, b| a[1].total_cmp(&b[1]));
        let [a, b, c] = by_y;
        let slope = |a: [f32; 2], b: [f32; 2]| (b[0] - a[0]) / (b[1] - a[1]);
        let (long, upper, lower) = (slope(a, c), slope(a, b), slope(b, c));
        for y in first(a[1])..first(c[1]).min(self.height) {
            let yc = y as i32 as f32 + 0.5;
            let u = a[0] + (yc - a[1]) * long;
            let v = if yc < b[1] { a[0] + (yc - a[1]) * upper } else { b[0] + (yc - b[1]) * lower };
            let (x_start, x_end) = (first(u.min(v)), first(u.max(v)).min(self.width));
            if x_start >= x_end {
                continue;
            }
            let oy = yc - p[0][1];
            let start = [0, 1, 2, 3].map(|k| p[0][k + 2] + dy[k] * oy);
            let row = &mut self.color[y * self.width + x_start..y * self.width + x_end];
            for (x, pixel) in (x_start..).zip(row) {
                let ox = x as i32 as f32 + 0.5 - p[0][0];
                let iz = start[0] + dx[0] * ox;
                if visible(x, y, iz) {
                    let z = 1.0 / iz;
                    let attr = [1, 2, 3].map(|k| (start[k] + dx[k] * ox) * z);
                    if let Some(c) = shade(attr, *pixel) {
                        *pixel = c;
                        drawn(x, y, iz);
                    }
                }
            }
        }
    }
}

/// First pixel whose centre is not before `v`. Rounds up without a call into
/// the C library.
fn first(v: f32) -> usize {
    let v = (v - 0.5).max(0.0);
    let whole = v as i32;
    (whole + (v > whole as f32) as i32) as usize
}

/// Packs 0..1 channels as 0RGB.
pub fn pack(c: [f32; 3]) -> u32 {
    let f = |v: f32| (v.clamp(0.0, 1.0) * 255.0 + 0.5) as i32 as u32;
    f(c[0]) << 16 | f(c[1]) << 8 | f(c[2])
}
