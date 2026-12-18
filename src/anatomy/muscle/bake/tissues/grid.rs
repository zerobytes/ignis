use super::*;

pub(super) struct Grid {
    pub dims: [usize; 3],
    pub pitch: f32,
    pub origin: Vec3,
}
const LIMIT: usize = 24_000_000;
const BAND: f32 = 1.6;

impl Grid {
    pub fn new(src: &Sources) -> Result<Self> {
        let mut lo = Vec3::splat(f32::INFINITY);
        let mut hi = -lo;
        for &(tri, _) in &src.0 {
            for p in tri {
                if !p.is_finite() {
                    return Err(invalid("Invalid posed tissue source"));
                }
                lo = lo.min(p);
                hi = hi.max(p);
            }
        }
        // Keep the same sampling and origin across different layer choices.
        // Maximum reference offsets: 14 + 4 + 2*(12+18) mm, plus
        // room for local relaxation and the outer cell stencil.
        let margin = Vec3::splat(102. / 1800.);
        let span = hi - lo + 2. * margin;
        let mut pitch = 0.00165;
        loop {
            let dims = (span / pitch)
                .ceil()
                .as_uvec3()
                .to_array()
                .map(|n| n as usize + 1);
            if dims.iter().all(|&n| n < 2048) && dims.iter().product::<usize>() <= LIMIT {
                return Ok(Self {
                    dims,
                    pitch,
                    origin: lo - margin,
                });
            }
            pitch *= 1.04;
            if pitch > 0.006 {
                return Err(invalid("Pose exceeds tissue grid budget"));
            }
        }
    }

    /// Exact point/triangle distances in a narrow band, in cell units.
    /// Carry a deposit multiplier along the closest source's distance front.
    pub fn distance(&self, src: Sources) -> (Vec<f32>, Vec<Deposit>) {
        let [nx, ny, nz] = self.dims;
        let plane = nx * ny;
        let mut d = vec![128f32; plane * nz];
        let mut gain = vec![Deposit::default(); d.len()];
        for (tri, weight) in src.0 {
            let [a, b, c] = tri.map(|v| (v - self.origin) / self.pitch);
            let lo = (a.min(b).min(c) - Vec3::splat(BAND)).ceil().as_uvec3();
            let hi = (a.max(b).max(c) + Vec3::splat(BAND)).as_uvec3();
            let n = (b - a).cross(c - a).normalize_or_zero();
            let edges = [(a, b - a), (b, c - b), (c, a - c)]
                .map(|(p, e)| (p, e, n.cross(e), e.length_squared().max(1e-15).recip()));
            for z in lo.z..=hi.z {
                for y in lo.y..=hi.y {
                    let offset = z as usize * plane + y as usize * nx;
                    for x in lo.x..=hi.x {
                        let i = offset + x as usize;
                        let p = vec3(x as f32, y as f32, z as f32);
                        let h = (p - a).dot(n).abs();
                        if h > BAND || h >= d[i] {
                            continue;
                        }
                        let mut dist = h;
                        if n == Vec3::ZERO
                            || edges.iter().any(|&(o, _, side, _)| (p - o).dot(side) < 0.)
                        {
                            let mut best = f32::INFINITY;
                            for (o, e, _, inv) in edges {
                                let delta = p - o;
                                let t = (delta.dot(e) * inv).clamp(0., 1.);
                                best = best.min((delta - t * e).length_squared());
                            }
                            dist = best.sqrt();
                        }
                        if dist <= BAND && dist < d[i] {
                            d[i] = dist;
                            gain[i] = weight;
                        }
                    }
                }
            }
        }
        // Upwind extension. Sweep all octants, including oblique surfaces.
        for mask in 0..8 {
            for k in 1..nz - 1 {
                let z = if mask & 4 == 0 { k } else { nz - 1 - k };
                for j in 1..ny - 1 {
                    let y = if mask & 2 == 0 { j } else { ny - 1 - j };
                    let start = z * plane + y * nx;
                    for l in 1..nx - 1 {
                        let i = start + if mask & 1 == 0 { l } else { nx - 1 - l };
                        if d[i] <= BAND {
                            continue;
                        }
                        let near = |step| {
                            if d[i - step] < d[i + step] {
                                i - step
                            } else {
                                i + step
                            }
                        };
                        let mut a = near(1);
                        let mut b = near(nx);
                        let mut c = near(plane);
                        if d[b] < d[a] {
                            std::mem::swap(&mut a, &mut b);
                        }
                        if d[c] < d[a] {
                            std::mem::swap(&mut a, &mut c);
                        }
                        if d[a] >= d[i] {
                            continue;
                        }
                        let (x, y, z) = (d[a], d[b].min(d[c]), d[b].max(d[c]));
                        let mut value = x + 1.;
                        if value > y {
                            value = (x + y + (2. - (x - y).powi(2)).sqrt()) * 0.5;
                            if value > z {
                                value = (x
                                    + y
                                    + z
                                    + (3. - (x - y).powi(2) - (y - z).powi(2) - (z - x).powi(2))
                                        .max(0.)
                                        .sqrt())
                                    / 3.;
                            }
                        }
                        if value < d[i] {
                            d[i] = value;
                            gain[i] = gain[a];
                        }
                    }
                }
            }
        }
        // Any axis-aligned lattice edge crossing a triangle has a vertex
        // within half a cell. Use that barrier to seal even thin tendons.
        self.seal(&mut d, 0.51);
        for value in &mut d {
            *value -= 0.58;
        }
        (d, gain)
    }

    /// Scanline flood of exterior air. Never emit the walls of buried voids.
    pub fn seal(&self, v: &mut [f32], threshold: f32) {
        let [nx, ny, _] = self.dims;
        let plane = nx * ny;
        let mut exterior = vec![false; v.len()];
        let mut stack = vec![0usize];
        while let Some(i) = stack.pop() {
            if exterior[i] {
                continue;
            }
            let row = i - i % nx;
            let mut start = i;
            while start > row && v[start - 1] > threshold && !exterior[start - 1] {
                start -= 1;
            }
            let mut end = i + 1;
            while end < row + nx && v[end] > threshold && !exterior[end] {
                end += 1;
            }
            exterior[start..end].fill(true);
            for delta in [nx, plane] {
                for a in [start.wrapping_sub(delta), start + delta] {
                    if a >= v.len() || (delta == nx && a / plane != i / plane) {
                        continue;
                    }
                    let mut run = false;
                    for j in a..a + (end - start) {
                        let air = !exterior[j] && v[j] > threshold;
                        if air && !run {
                            stack.push(j);
                        }
                        run = air;
                    }
                }
            }
        }
        for (s, air) in v.iter_mut().zip(exterior) {
            if !air && *s > threshold {
                *s = -*s;
            }
        }
    }

    /// Separable running averages. Each pass transposes the next axis into
    /// the contiguous dimension. Three rotations restore the original order.
    pub fn filter(&self, v: &mut [f32], radius: usize) {
        let mut tmp = vec![0.; v.len()];
        let mut src = &mut *v;
        let mut dst = tmp.as_mut_slice();
        for n in self.dims {
            let rows = src.len() / n;
            for (row, line) in src.chunks_exact(n).enumerate() {
                let mut sum = 0f64;
                let mut lo = 0;
                let mut hi = 0;
                for x in 0..n {
                    while hi < (x + radius + 1).min(n) {
                        sum += line[hi] as f64;
                        hi += 1;
                    }
                    while lo + radius < x {
                        sum -= line[lo] as f64;
                        lo += 1;
                    }
                    dst[row + x * rows] = (sum / (hi - lo) as f64) as f32;
                }
            }
            std::mem::swap(&mut src, &mut dst);
        }
        dst.copy_from_slice(src);
    }
}
