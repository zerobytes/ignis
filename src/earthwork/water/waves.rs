//! Short waves riding on the hydraulic surface. Only the underlying grid
//! owns water. The local wave equation carries signed displacement and its
//! time derivative, in metres and m/s, in a moving, world-aligned window.
use super::{Grid, WET};
use glam::{IVec2, Vec2, Vec3};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

pub const MAX_SIDE: usize = 96;
pub(crate) const PACKED: usize = MAX_SIDE * MAX_SIDE / 8;

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct Waves {
    /// Local wave samples per axis. Zero suspends short waves.
    pub resolution: u32,
    pub cell_m: f32,
    pub contact: f32,
    pub damping_per_s: f32,
    pub wind: f32,
    pub caustics: f32,
}
impl Default for Waves {
    fn default() -> Self {
        Self {
            resolution: 64,
            cell_m: 0.08,
            contact: 1.,
            damping_per_s: 1.8,
            wind: 1.,
            caustics: 0.6,
        }
    }
}
impl Waves {
    pub(crate) fn valid(self) -> bool {
        (self.resolution == 0 || (8..=MAX_SIDE as u32).contains(&self.resolution))
            && (0.02..=1.).contains(&self.cell_m)
            && (0.1..=12.).contains(&self.damping_per_s)
            && [self.contact, self.wind, self.caustics]
                .into_iter()
                .all(|v| (0. ..=2.).contains(&v))
    }
}

#[derive(Clone, Copy, Default)]
struct Contact {
    point: Vec2,
    sole_y: f32,
    immersion: f32,
    radius: f32,
}

// Sample the overlap of a pair of legs, approximated by one cylinder
// of equivalent area starting at the sole. Blend across cell boundaries
// instead of rounding a sub-cell footprint to one column.
fn contact(grid: &Grid, base_depth: &[f32], feet: Vec3, radius: f32) -> Contact {
    let point = Vec2::new(feet.x, feet.z);
    let uv = (point - Vec2::new(grid.origin.x, grid.origin.z)) / grid.cell - Vec2::splat(0.5);
    let mut immersion = 0.;
    let base = uv.floor().as_ivec2();
    for z in base.y..=base.y + 1 {
        for x in base.x..=base.x + 1 {
            if x < 0 || z < 0 || x >= grid.nx as i32 || z >= grid.nz as i32 {
                continue;
            }
            let i = grid.index(x as usize, z as usize);
            let base = base_depth.get(i).copied().unwrap_or(0.);
            let d = grid.water.depth[i] + base;
            if d <= WET {
                continue;
            }
            let bed = grid.column_top(i) - base;
            let overlap = (bed + d).min(feet.y + 2. * radius) - bed.max(feet.y);
            let w = Vec2::ONE - (uv - Vec2::new(x as f32, z as f32)).abs();
            immersion += w.x * w.y * overlap.max(0.);
        }
    }
    Contact {
        point,
        sole_y: feet.y,
        immersion,
        radius: 0.45 * radius,
    }
}

/// Distribute the submerged solid's volume as smooth pressure head, never
/// a water source. Preserve the ordinary sphere model for authored machines.
pub(crate) fn displace_feet(grid: &mut Grid, body: Option<(Vec3, f32)>, gain: f32) {
    grid.water.excluded.fill(0.);
    let Some((feet, r)) = body else { return };
    if gain == 0. {
        return;
    }
    let c = contact(grid, &[], feet, r);
    if c.immersion <= 0. {
        return;
    }
    let reach = grid.cell * 1.6 + c.radius;
    let (x0, x1, z0, z1) = grid.window(feet, reach);
    let mut sum = 0.;
    for z in z0..z1 {
        for x in x0..x1 {
            let i = grid.index(x, z);
            let (cx, cz) = grid.centre(x, z);
            let w = (1. - c.point.distance_squared(Vec2::new(cx, cz)) / reach.powi(2))
                .max(0.)
                .powi(2);
            if grid.water.depth[i] > WET {
                grid.water.excluded[i] = w;
                sum += w;
            }
        }
    }
    let head = gain * std::f32::consts::PI * c.radius.powi(2) * c.immersion / grid.cell.powi(2);
    for z in z0..z1 {
        for x in x0..x1 {
            let i = grid.index(x, z);
            grid.water.excluded[i] =
                (grid.water.excluded[i] * head / sum.max(1e-6)).min(grid.water.depth[i] * 0.25);
        }
    }
}

#[derive(Default)]
pub(crate) struct Field {
    side: usize,
    dx: f32,
    origin: Vec2,
    previous: Option<Contact>,
    active: bool,
    height: Vec<f32>,
    velocity: Vec<f32>,
    depth: Vec<f32>,
    fringe: Vec<f32>,
    scratch: Vec<f32>,
    drift: Vec<Vec2>,
    max_drift: f32,
    peak: f32,
    step_us: f64,
}
impl Field {
    pub(crate) fn configure(&mut self, s: Waves) {
        if s.resolution as usize != self.side || s.cell_m != self.dx || s.contact == 0. {
            *self = Self {
                side: s.resolution as usize,
                dx: s.cell_m,
                ..Default::default()
            };
        }
    }

    // Integer translation keeps crests fixed in the world. Outside cells
    // enter at rest. No reprojection across teleports.
    fn follow(&mut self, p: Vec2) {
        let n = self.side;
        let next = (p / self.dx - Vec2::splat((n - 1) as f32 * 0.5)).round() * self.dx;
        let delta = ((next - self.origin) / self.dx)
            .round()
            .clamp(Vec2::splat(-(n as f32)), Vec2::splat(n as f32))
            .as_ivec2();
        self.origin = next;
        if self.height.is_empty() {
            for v in [
                &mut self.height,
                &mut self.velocity,
                &mut self.depth,
                &mut self.fringe,
                &mut self.scratch,
            ] {
                v.resize(n * n, 0.);
            }
        } else if delta != IVec2::ZERO {
            for v in [&mut self.height, &mut self.velocity] {
                self.scratch.fill(0.);
                if delta.abs().max_element() < n as i32 {
                    let start = (-delta).max(IVec2::ZERO);
                    let end = IVec2::splat(n as i32) - delta.max(IVec2::ZERO);
                    let width = (end.x - start.x) as usize;
                    for z in start.y..end.y {
                        let to = z as usize * n + start.x as usize;
                        let from = (z + delta.y) as usize * n + (start.x + delta.x) as usize;
                        self.scratch[to..to + width].copy_from_slice(&v[from..from + width]);
                    }
                }
                std::mem::swap(v, &mut self.scratch);
            }
        }
    }

    // Backtrace the short-wave displacement and its time derivative together.
    // A substep can move at most one cell per axis. Block dry donors and
    // corner shortcuts as in the wave stencil. This transports no water mass.
    fn advect(&mut self, dt: f32) {
        if self.max_drift <= 0.0001 {
            return;
        }
        let n = self.side;
        let passes = (self.max_drift * dt / self.dx).ceil().max(1.) as usize;
        let scale = dt / (passes as f32 * self.dx);
        for _ in 0..passes {
            for field in [&mut self.height, &mut self.velocity] {
                for i in n..n * (n - 1) {
                    if self.depth[i] == 0. {
                        self.scratch[i] = 0.;
                        continue;
                    }
                    let d = self.drift[i] * scale;
                    let x = if d.x > 0. { i - 1 } else { i + 1 };
                    let z = if d.y > 0. { i - n } else { i + n };
                    let diagonal = x + z - i;
                    let donor = |j| {
                        if self.depth[j] > 0. {
                            field[j]
                        } else {
                            field[i]
                        }
                    };
                    let corner = if self.depth[x] == 0. && self.depth[z] == 0. {
                        field[i]
                    } else {
                        donor(diagonal)
                    };
                    let mix = |a: f32, b: f32| a + d.x.abs() * (b - a);
                    let row = mix(field[i], donor(x));
                    self.scratch[i] = row + d.y.abs() * (mix(donor(z), corner) - row);
                }
                field[n..n * (n - 1)].copy_from_slice(&self.scratch[n..n * (n - 1)]);
            }
        }
    }

    pub(crate) fn step(
        &mut self,
        level: &super::regional::Level,
        body: Option<(Vec3, f32)>,
        s: Waves,
        dt: f32,
    ) {
        let grid = &level.grid;
        let base_depth = &level.base_depth;
        self.configure(s);
        if self.side == 0 || s.contact == 0. {
            return;
        }
        self.step_us = 0.;
        self.max_drift = 0.;
        let current = body.map(|(feet, r)| contact(grid, base_depth, feet, r));
        let old = std::mem::replace(&mut self.previous, current);
        let Some(c) = current.or(old).or_else(|| {
            self.active.then(|| Contact {
                point: self.origin + Vec2::splat(self.dx * (self.side - 1) as f32 * 0.5),
                ..Default::default()
            })
        }) else {
            return;
        };
        let prev = old.unwrap_or(c);
        let travel = prev.point.distance(c.point);
        let submerged = c.immersion.max(prev.immersion);
        let moving = current.is_some()
            && submerged > WET
            && travel < (dt * 24.).max(c.radius * 2.)
            && (travel > 0.0001 || (c.sole_y - prev.sole_y).abs() > 0.0005);
        if !self.active && !moving {
            return;
        }
        let start = std::time::Instant::now();
        self.follow(c.point);
        let n = self.side;
        let dx = self.dx;
        let radius = (1.5 * c.radius).max(1.6 * dx);
        let amplitude = s.contact * 0.075 * (c.radius * 1.5 / radius).powi(2);
        let weight = |p: Vec2, foot: Contact| {
            let r2 = p.distance_squared(foot.point) / radius.powi(2);
            (1. - r2).max(0.).powi(2) * foot.immersion.min(0.22)
        };
        // Leave half a sample for snapping. Absorb around the actual
        // contact, so the four sides of the storage window cannot reflect
        // a moving square or cut through a wake as the window translates.
        let inv_radius_sq = (dx * (n as f32 * 0.5 - 1.)).powi(2).recip();
        let mut max_depth = 0.0_f32;
        self.drift.resize(n * n, Vec2::ZERO);
        for z in 0..n {
            for x in 0..n {
                let i = z * n + x;
                let p = self.origin + Vec2::new(x as f32, z as f32) * dx;
                let r2 = p.distance_squared(c.point) * inv_radius_sq;
                let column = (r2 < 1.).then(|| grid.column_at(p.x, p.y)).flatten();
                let d = column.map_or(0., |j| grid.water.depth[j] + base_depth[j]);
                if d <= WET || x == 0 || z == 0 || x + 1 == n || z + 1 == n {
                    self.depth[i] = 0.;
                    self.velocity[i] = 0.;
                    self.height[i] = 0.;
                    continue;
                }
                let t = ((r2 - 0.42) / 0.58).clamp(0., 1.);
                self.fringe[i] = t * t * (3. - 2. * t);
                self.depth[i] = d.min(0.6);
                let j = column.expect("wet sample has a water column");
                let drift = (level.base_velocity[j] + level.velocity(j)).clamp_length_max(5.);
                self.drift[i] = drift;
                self.max_drift = self.max_drift.max(drift.abs().max_element());
                max_depth = max_depth.max(self.depth[i]);
                if moving {
                    // A translating source leaves a trough behind it. A
                    // stationary body cannot keep injecting a train of waves.
                    self.height[i] += amplitude * (weight(p, c) - weight(p, prev));
                }
            }
        }
        self.advect(dt);
        // Nine-point Laplacian with axial:diagonal weights 4:1. Use the
        // same depth on both ends of each link. Dry walls block transport.
        let steps = (dt * (9.81 * max_depth).sqrt() / (dx * 0.55))
            .ceil()
            .max(1.) as usize;
        let h = dt / steps as f32;
        let scale = 9.81 * h / (6. * dx * dx);
        let drag = (-s.damping_per_s * h).exp();
        // Let the zero-frequency mode decay too, even in an isolated
        // pool with no absorbing boundary. It carries no water mass.
        let relax = (-0.25 * s.damping_per_s * h).exp();
        let mut energy = 0.0_f32;
        self.peak = 0.;
        for _ in 0..steps {
            for z in 1..n - 1 {
                for x in 1..n - 1 {
                    let i = z * n + x;
                    let d = self.depth[i];
                    if d == 0. {
                        continue;
                    }
                    let flux = |j: usize| (self.height[j] - self.height[i]) * d.min(self.depth[j]);
                    let axial = flux(i - 1) + flux(i + 1) + flux(i - n) + flux(i + n);
                    // Do not let waves leak through a dry corner connecting
                    // two otherwise separate pools.
                    let across = |a: usize, b: usize, j: usize| {
                        if self.depth[a] == 0. && self.depth[b] == 0. {
                            0.
                        } else {
                            flux(j)
                        }
                    };
                    let diagonal = across(i - n, i - 1, i - n - 1)
                        + across(i - n, i + 1, i - n + 1)
                        + across(i + n, i - 1, i + n - 1)
                        + across(i + n, i + 1, i + n + 1);
                    let absorb = 1. - (h * 32.).min(1.) * self.fringe[i];
                    self.velocity[i] =
                        (self.velocity[i] + scale * (4. * axial + diagonal)) * drag * absorb;
                    let cap = (d * 0.25).min(0.05);
                    let y =
                        ((self.height[i] + h * self.velocity[i]) * absorb * relax).clamp(-cap, cap);
                    self.scratch[i] = y;
                    self.peak = self.peak.max(y.abs());
                    energy = energy.max(y.abs() + 0.05 * self.velocity[i].abs());
                }
            }
            for (i, y) in self.height.iter_mut().enumerate() {
                if self.depth[i] > 0. {
                    *y = self.scratch[i];
                }
            }
        }
        self.step_us = start.elapsed().as_secs_f64() * 1e6;
        self.active = energy > 0.00005;
        if !self.active {
            self.height.fill(0.);
            self.velocity.fill(0.);
            self.peak = 0.;
        }
    }

    pub(crate) fn reading(&self, p: Vec2) -> serde_json::Value {
        let q = ((p - self.origin) / self.dx.max(0.02)).round().as_ivec2();
        let inside = self.active && q.min_element() >= 0 && q.max_element() < self.side as i32;
        serde_json::json!({"resolution": self.side, "cell_m": self.dx, "active": self.active,
            "step_us":self.step_us, "peak_m":self.peak, "height_m":inside.then(|| self.height[q.y as usize*self.side+q.x as usize])})
    }

    /// Pack two signed slopes per sample. The render pass interpolates
    /// them independently of the much coarser hydraulic mesh.
    pub(crate) fn pack(&self, offset: Vec2, out: &mut [[u32; 4]; PACKED]) -> [f32; 4] {
        if !self.active {
            return [0.; 4];
        }
        let n = self.side;
        for z in 1..n - 1 {
            for x in 1..n - 1 {
                let i = z * n + x;
                if self.depth[i] == 0. {
                    continue;
                }
                let slope = |a: usize, b: usize| {
                    let v = |j| {
                        if self.depth[j] > 0. {
                            self.height[j]
                        } else {
                            self.height[i]
                        }
                    };
                    (((v(b) - v(a)) * ((1. - self.fringe[i]) * 127. / (0.6 * self.dx)))
                        .round()
                        .clamp(-127., 127.) as i8) as u8
                };
                let word = u16::from_le_bytes([slope(i - 1, i + 1), slope(i - n, i + n)]);
                out[i / 8][(i / 2) % 4] |= u32::from(word) << ((i % 2) * 16);
            }
        }
        let corner = self.origin - offset;
        [corner.x, corner.y, self.dx, n as f32]
    }
}
