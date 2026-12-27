//! Procedural textures imitating the look of the originals (which belong to
//! Microsoft and are not included).

/// Square ARGB texture.
pub struct Texture {
    size: usize,
    px: Vec<u32>,
}

impl Texture {
    /// Builds a texture from a function of `u, v` in 0..1 (v down).
    fn new(size: usize, f: impl Fn(f32, f32) -> [f32; 4]) -> Self {
        let px = (0..size * size)
            .map(|i| {
                let at = |k: usize| (k as f32 + 0.5) / size as f32;
                let c = f(at(i % size), at(i / size)).map(|v| (v.clamp(0.0, 1.0) * 255.0) as u32);
                c[3] << 24 | c[0] << 16 | c[1] << 8 | c[2]
            })
            .collect();
        Texture { size, px }
    }

    /// Bilinear, repeating lookup.
    #[inline]
    pub fn sample(&self, u: f32, v: f32) -> u32 {
        let mask = self.size as i32 - 1;
        let scale = self.size as f32 * 256.0;
        let (x, y) = ((u * scale) as i32 - 128, (v * scale) as i32 - 128);
        let (fx, fy) = ((x & 255) as u32, (y & 255) as u32);
        let (x, y) = (x >> 8, y >> 8);
        let at = |x: i32, y: i32| self.px[((y & mask) * self.size as i32 + (x & mask)) as usize];
        // Two channels at a time, 8 bits apart.
        let mix = |a: u32, b: u32, t: u32| {
            let lo = ((a & 0xFF00FF) * (256 - t) + (b & 0xFF00FF) * t) >> 8 & 0xFF00FF;
            let hi = (a >> 8 & 0xFF00FF) * (256 - t) + (b >> 8 & 0xFF00FF) * t & 0xFF00FF00;
            hi | lo
        };
        mix(mix(at(x, y), at(x + 1, y), fx), mix(at(x, y + 1), at(x + 1, y + 1), fx), fy)
    }
}

/// Larger, prefiltered copies of an opaque texture. A plain nearest lookup in
/// the right copy looks like filtering, costs one memory access, and stays in
/// the processor cache for distant surfaces.
pub struct Mipmap {
    /// Halving sizes, down to 1x1.
    levels: Vec<Vec<u32>>,
}

impl Mipmap {
    /// Starts at `k` times the size of `t`; both must be powers of two.
    pub fn new(t: &Texture, k: usize) -> Self {
        let mut size = t.size * k;
        let at = |i: usize| (i as f32 + 0.5) / size as f32;
        let mut levels: Vec<Vec<u32>> =
            vec![(0..size * size).map(|i| t.sample(at(i % size), at(i / size)) & 0xFFFFFF).collect()];
        while size > 1 {
            let (big, half) = (levels.last().unwrap(), size / 2);
            let next = (0..half * half)
                .map(|i| {
                    let c = i / half * 2 * size + i % half * 2;
                    let four = [big[c], big[c + 1], big[c + size], big[c + size + 1]];
                    let sum = |shift: u32| four.iter().map(|p| p >> shift & 255).sum::<u32>() / 4 << shift;
                    sum(16) | sum(8) | sum(0)
                })
                .collect();
            levels.push(next);
            size = half;
        }
        Mipmap { levels }
    }

    /// Copy to use when neighbouring pixels are `2^lod` of the texture apart,
    /// and the log2 of its size.
    pub fn level(&self, lod: i32) -> (&[u32], u32) {
        let last = self.levels.len() as i32 - 1;
        let level = (last + lod).clamp(0, last);
        (&self.levels[level as usize], (last - level) as u32)
    }
}

fn hash(x: i32, y: i32, seed: i32) -> f32 {
    let mut h = (x.wrapping_mul(374761393) ^ y.wrapping_mul(668265263) ^ seed.wrapping_mul(1274126177)) as u32;
    h = (h ^ h >> 13).wrapping_mul(1274126177);
    ((h ^ h >> 16) & 0xFFFF) as f32 / 65535.0
}

/// Smooth noise repeating every `nx` by `ny` cells.
fn noise(u: f32, v: f32, nx: i32, ny: i32, seed: i32) -> f32 {
    let (x, y) = (u * nx as f32, v * ny as f32);
    let (ix, iy) = (x.floor() as i32, y.floor() as i32);
    let s = |t: f32| t * t * (3.0 - 2.0 * t);
    let (fx, fy) = (s(x - x.floor()), s(y - y.floor()));
    let at = |a: i32, b: i32| hash((ix + a).rem_euclid(nx), (iy + b).rem_euclid(ny), seed);
    let top = at(0, 0) * (1.0 - fx) + at(1, 0) * fx;
    let low = at(0, 1) * (1.0 - fx) + at(1, 1) * fx;
    top * (1.0 - fy) + low * fy
}

fn mix(a: [f32; 3], b: [f32; 3], t: f32) -> [f32; 3] {
    let t = t.clamp(0.0, 1.0);
    std::array::from_fn(|k| a[k] + (b[k] - a[k]) * t)
}

fn rgba(c: [f32; 3], a: f32) -> [f32; 4] {
    [c[0], c[1], c[2], a]
}

/// Dark red bricks with pale mortar: four rows of two bricks per cell.
pub fn wall() -> Texture {
    Texture::new(128, |u, v| {
        let row = (v * 4.0).floor();
        let x = (u * 2.0 + if row as i32 % 2 == 0 { 0.62 } else { 0.12 }).fract();
        let y = (v * 4.0).fract();
        let wobble = (noise(u, v, 24, 24, 1) - 0.5) * 0.05;
        // Distance to the nearest brick edge, in units of a brick's height.
        let edge = (x.min(1.0 - x) * 2.0).min(y.min(1.0 - y)) + wobble;
        let grain = noise(u, v, 32, 48, 2) * 0.6 + noise(u, v, 8, 16, 3) * 0.4;
        let mut brick = mix([0.30, 0.0, 0.01], [0.58, 0.02, 0.05], grain);
        // Shadow along the bottom and right edges.
        if (1.0 - y).min((1.0 - x) * 2.0) < 0.17 {
            brick = mix(brick, [0.12, 0.0, 0.0], 0.55);
        }
        let mortar = mix([0.74, 0.66, 0.69], [0.98, 0.93, 0.95], noise(u, v, 64, 64, 4));
        rgba(mix(mortar, brick, (edge - 0.065) / 0.03), 1.0)
    })
}

/// Rippled orange-brown floor.
pub fn floor() -> Texture {
    Texture::new(64, |u, v| {
        let n = noise(u, v, 5, 14, 5) * 0.35 + noise(u, v, 12, 30, 6) * 0.65;
        rgba(mix([0.62, 0.39, 0.13], [0.79, 0.54, 0.26], n), 1.0)
    })
}

/// Speckled ceiling tiles in a brick pattern.
pub fn ceiling() -> Texture {
    Texture::new(128, |u, v| {
        let row = (v * 6.0).floor();
        let x = (u * 3.0 + if row as i32 % 2 == 0 { 0.0 } else { 0.5 }).fract();
        let y = (v * 6.0).fract();
        let speck = hash((u * 128.0) as i32, (v * 128.0) as i32, 7);
        let base = 0.62 + 0.38 * speck.sqrt();
        let g = if x < 0.045 || y < 0.09 {
            0.52
        } else if x > 0.955 || y > 0.91 {
            0.93
        } else {
            base
        };
        [g, g, g, 1.0]
    })
}

/// A table with toy bricks and a globe, standing in for the wall picture.
pub fn picture() -> Texture {
    Texture::new(128, |u, v| {
        let mut c = mix([0.55, 0.50, 0.38], [0.42, 0.38, 0.28], v);
        if (0.08..0.38).contains(&u) && (0.15..0.48).contains(&v) {
            let frame = !(0.10..0.36).contains(&u) || !(0.17..0.46).contains(&v) || (u - 0.23).abs() < 0.008;
            let leaf = noise(u, v, 30, 30, 8);
            c = if frame { [0.85; 3] } else { mix([0.05, 0.12, 0.05], [0.35, 0.6, 0.25], leaf) };
        }
        let (tx, ty) = ((u - 0.5) / 0.6, (v - 0.92) / 0.36);
        if tx * tx + ty * ty < 1.0 {
            c = mix([0.42, 0.24, 0.12], [0.55, 0.34, 0.18], noise(u, v, 6, 30, 9));
        }
        let (gx, gy) = ((u - 0.70) / 0.27, (v - 0.34) / 0.27);
        let r2 = gx * gx + gy * gy;
        if r2 < 1.0 {
            let land = noise(u, v, 11, 11, 10) > 0.56;
            let c0 = if land { [0.75, 0.75, 0.15] } else { [0.12, 0.2, 0.75] };
            c = c0.map(|k| k * (1.1 - 0.7 * r2 * (0.6 + 0.4 * gx)));
        }
        let colors = [[0.85, 0.1, 0.1], [0.95, 0.8, 0.1], [0.1, 0.65, 0.2], [0.15, 0.25, 0.85], [0.95, 0.95, 0.95]];
        for i in 0..16 {
            let (bx, by) = (0.16 + 0.62 * hash(i, 1, 11), 0.62 + 0.24 * hash(i, 2, 11));
            let (dx, dy) = (u - bx, v - by);
            if (0.0..0.11).contains(&dx) && (0.0..0.055).contains(&dy) {
                c = colors[i as usize % 5].map(|k: f32| if dy < 0.015 { k } else { k * 0.72 });
            }
        }
        rgba(c, 1.0)
    })
}

/// The smiley that marks the exit.
pub fn smiley() -> Texture {
    Texture::new(128, |u, v| {
        let (x, y) = (u * 2.0 - 1.0, v * 2.0 - 1.0);
        let r = (x * x + y * y).sqrt();
        if r > 0.97 {
            return [0.0; 4];
        }
        let light = 1.0 - 0.55 * ((x + 0.3).powi(2) + (y + 0.3).powi(2)).sqrt().powi(2) / 1.6;
        let mut c = [light, light, 0.05];
        let eye = ((x.abs() - 0.4).powi(2) + (y + 0.42).powi(2)).sqrt() < 0.13;
        let (mx, my) = (x, y + 0.15);
        let mr = (mx * mx + my * my).sqrt();
        if eye || ((mr - 0.66).abs() < 0.085 && my > 0.33) {
            c = [0.05, 0.05, 0.8];
        }
        rgba(c, 1.0)
    })
}

/// Strokes of a letter as polylines; x and y in 0..1, y down, lowercase
/// letters start at 0.35.
fn strokes(ch: u8) -> &'static [&'static [(f32, f32)]] {
    match ch {
        b'S' => &[&[(0.85, 0.16), (0.65, 0.04), (0.35, 0.04), (0.14, 0.16), (0.14, 0.34), (0.3, 0.45), (0.7, 0.54), (0.87, 0.67), (0.87, 0.84), (0.65, 0.96), (0.32, 0.96), (0.12, 0.83)]],
        b't' => &[&[(0.45, 0.1), (0.45, 0.82), (0.56, 0.95), (0.78, 0.95)], &[(0.18, 0.37), (0.78, 0.37)]],
        b'a' => &[&[(0.2, 0.42), (0.4, 0.35), (0.65, 0.35), (0.8, 0.46), (0.8, 0.96)], &[(0.8, 0.6), (0.4, 0.62), (0.18, 0.74), (0.2, 0.9), (0.4, 0.96), (0.62, 0.92), (0.8, 0.78)]],
        b'r' => &[&[(0.28, 0.35), (0.28, 0.96)], &[(0.28, 0.55), (0.5, 0.37), (0.8, 0.36)]],
        b'O' => &[&[(0.35, 0.04), (0.65, 0.04), (0.88, 0.25), (0.88, 0.75), (0.65, 0.96), (0.35, 0.96), (0.12, 0.75), (0.12, 0.25), (0.35, 0.04)]],
        b'p' => &[&[(0.2, 0.35), (0.2, 1.0)], &[(0.2, 0.45), (0.45, 0.35), (0.7, 0.38), (0.82, 0.55), (0.75, 0.78), (0.5, 0.86), (0.2, 0.76)]],
        b'e' => &[&[(0.18, 0.64), (0.82, 0.64), (0.78, 0.45), (0.58, 0.35), (0.36, 0.37), (0.18, 0.55), (0.2, 0.82), (0.42, 0.96), (0.78, 0.9)]],
        b'n' => &[&[(0.2, 0.35), (0.2, 0.96)], &[(0.2, 0.52), (0.45, 0.35), (0.68, 0.37), (0.8, 0.52), (0.8, 0.96)]],
        b'G' => &[&[(0.86, 0.2), (0.65, 0.04), (0.35, 0.04), (0.12, 0.25), (0.12, 0.75), (0.35, 0.96), (0.65, 0.96), (0.86, 0.82), (0.86, 0.55), (0.55, 0.55)]],
        b'L' => &[&[(0.2, 0.04), (0.2, 0.96), (0.85, 0.96)]],
        _ => &[],
    }
}

/// Index of the letter covering `x, y`, both 0..1 over the text box.
fn letter_at(text: &str, x: f32, y: f32) -> Option<usize> {
    if !(0.0..1.0).contains(&x) || !(-0.1..1.1).contains(&y) {
        return None;
    }
    let col = x * text.len() as f32;
    let (i, x) = (col as usize, col.fract());
    let hit = strokes(text.as_bytes()[i]).iter().any(|line| {
        line.windows(2).any(|s| {
            let ((ax, ay), (bx, by)) = (s[0], s[1]);
            let (dx, dy) = (bx - ax, by - ay);
            let t = (((x - ax) * dx + (y - ay) * dy) / (dx * dx + dy * dy)).clamp(0.0, 1.0);
            // Letters are about half as wide as they are tall.
            ((x - ax - t * dx) / 0.12).powi(2) + ((y - ay - t * dy) / 0.065).powi(2) < 1.0
        })
    });
    hit.then_some(i)
}

/// Grey raised button with a four-colour flag and "Start".
pub fn start_button() -> Texture {
    Texture::new(256, |u, v| {
        let mut c = [0.76, 0.75, 0.76];
        let (x, y) = (u * 1.7, v);
        if x < 0.04 || y < 0.04 {
            c = [1.0; 3];
        } else if x > 1.66 || y > 0.96 {
            c = [0.1; 3];
        } else if x > 1.62 || y > 0.92 {
            c = [0.45; 3];
        }
        let wave = 0.03 * (x * 16.0).sin();
        let (fx, fy) = ((x - 0.16) / 0.36, (y - 0.26 - wave) / 0.48);
        if (0.0..1.0).contains(&fx) && (0.0..1.0).contains(&fy) {
            let gap = (fx - 0.5).abs() < 0.05 || (fy - 0.5).abs() < 0.05;
            c = match (gap, fx < 0.5, fy < 0.5) {
                (true, ..) => [0.05; 3],
                (_, true, true) => [0.85, 0.2, 0.1],
                (_, false, true) => [0.2, 0.6, 0.2],
                (_, true, false) => [0.15, 0.35, 0.8],
                _ => [0.95, 0.8, 0.1],
            };
        }
        if letter_at("Start", (x - 0.62) / 0.94, (y - 0.24) / 0.52).is_some() {
            c = [0.03; 3];
        }
        rgba(c, 0.72)
    })
}

/// Floating multicoloured "OpenGL".
pub fn opengl() -> Texture {
    Texture::new(128, |u, v| {
        const C: [[f32; 3]; 6] =
            [[1.0, 0.0, 0.0], [0.0, 0.85, 0.0], [0.1, 0.1, 1.0], [1.0, 0.1, 0.0], [1.0, 1.0, 0.0], [1.0, 0.0, 1.0]];
        letter_at("OpenGL", u, v * 1.2 - 0.1).map_or([0.0; 4], |i| rgba(C[i], 0.8))
    })
}

/// A brown rat in profile, facing right.
pub fn rat() -> Texture {
    Texture::new(128, |u, v| {
        let inside = |cx: f32, cy: f32, rx: f32, ry: f32| ((u - cx) / rx).powi(2) + ((v - cy) / ry).powi(2) < 1.0;
        let tail = u < 0.2 && (v - 0.84 - 0.05 * (u * 25.0).sin()).abs() < 0.025;
        let legs = v > 0.7 && v < 0.96 && [0.26, 0.34, 0.60, 0.68].iter().any(|&x| (u - x).abs() < 0.022);
        let fur = 0.25 + 0.3 * noise(u, v, 60, 40, 12);
        if inside(0.915, 0.52, 0.012, 0.03) {
            [0.0, 0.0, 0.0, 1.0]
        } else if inside(0.79, 0.36, 0.045, 0.13) || inside(0.985, 0.66, 0.015, 0.04) || tail || legs {
            [0.72, 0.5, 0.45, 1.0]
        } else if inside(0.42, 0.58, 0.30, 0.34) || inside(0.70, 0.60, 0.16, 0.24) || inside(0.86, 0.60, 0.13, 0.17) {
            [fur * 1.15, fur * 0.9, fur * 0.65, 1.0]
        } else {
            [0.0; 4]
        }
    })
}

/// Hills under a blue sky in a white border, for the flag of 3D Flying Objects.
pub fn landscape() -> Texture {
    Texture::new(128, |u, v| {
        if !(0.03..0.97).contains(&u) || !(0.04..0.96).contains(&v) {
            return [1.0; 4];
        }
        let sun = (u - 0.74).hypot(v - 0.27);
        let cloud = noise(u, v, 5, 9, 3) * noise(u, v, 11, 20, 4);
        let mut c = mix([0.10, 0.38, 0.92], [0.55, 0.80, 1.0], v / 0.65);
        c = mix(c, [1.0; 3], ((cloud - 0.3) * 4.0).clamp(0.0, 0.8));
        if sun < 0.11 {
            c = [1.0, 0.88, 0.15];
        }
        let hill = |c0: f32, height: f32, wide: f32| v > 1.0 - height * (1.0 - ((u - c0) / wide).powi(2));
        if hill(0.85, 0.42, 0.75) {
            c = mix([0.20, 0.62, 0.22], [0.10, 0.42, 0.14], v);
        }
        if hill(0.15, 0.36, 0.7) {
            c = mix([0.45, 0.82, 0.22], [0.16, 0.55, 0.12], (v - 0.6) * 2.5);
        }
        [c[0], c[1], c[2], 1.0]
    })
}
