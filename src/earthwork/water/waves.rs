//! Short waves riding on the hydraulic surface. Only the underlying grid
//! owns water. The local wave equation carries signed displacement and its
//! time derivative, in metres and m/s, in a moving, world-aligned window.
use super::{Grid, WET};
use glam::{IVec2, Vec2, Vec3};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

mod drops;
mod impact;
mod hull;
pub const MAX_SIDE: usize = 481;
pub const MIN_CELL: f32 = 0.01875;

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
            resolution: 481,
            cell_m: MIN_CELL,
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
            && (MIN_CELL..=1.).contains(&self.cell_m)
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
    last: Vec<f32>,
    air: Vec<f32>,
    lip: Vec<f32>,
    impacts: Vec<impact::Impact>,
    spray: drops::Spray,
    depth: Vec<f32>,
    fringe: Vec<f32>,
    scratch: Vec<f32>,
    drift: Vec<Vec2>,
    max_drift: f32,
    transported: Vec<Vec3>,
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
                &mut self.last,
                &mut self.air,
                &mut self.lip,
                &mut self.depth,
                &mut self.fringe,
                &mut self.scratch,
            ] {
                v.resize(n * n, 0.);
            }
        } else if delta != IVec2::ZERO {
            for v in [&mut self.height, &mut self.last, &mut self.air, &mut self.depth] {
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

    // Backtrace once per tick, sampling the same four neighbours for both
    // time levels and air. March long displacements to avoid crossing dry banks.
    fn advect(&mut self, dt: f32) {
        if self.max_drift <= 0.0001 {
            return;
        }
        let n = self.side;
        let scale = dt / self.dx;
        self.transported.resize(n * n, Vec3::ZERO);
        for z in 1..n - 1 {
            for x in 1..n - 1 {
                let i = z * n + x;
                if self.depth[i] == 0. {
                    continue;
                }
                let d = self.drift[i] * scale;
                let start = Vec2::new(x as f32, z as f32);
                let mut p = (start - d).clamp(Vec2::ZERO, Vec2::splat((n - 1) as f32 - 0.001));
                let steps = d.abs().max_element().ceil() as usize;
                if steps > 1 {
                    let mut last = i;
                    for k in 1..=steps {
                        let q = start.lerp(p, k as f32 / steps as f32).round().as_uvec2();
                        let j = q.y as usize * n + q.x as usize;
                        if self.depth[j] == 0.
                            || (self.depth[last / n * n + j % n] == 0.
                                && self.depth[j / n * n + last % n] == 0.)
                        {
                            p = start;
                            break;
                        }
                        last = j;
                    }
                }
                let base = p.floor();
                let a = base.y as usize * n + base.x as usize;
                let f = p - base;
                let read = |j: usize| {
                    let j = if self.depth[j] > 0.
                        && (self.depth[i / n * n + j % n] > 0.
                            || self.depth[j / n * n + i % n] > 0.)
                    {
                        j
                    } else {
                        i
                    };
                    Vec3::new(self.height[j], self.last[j], self.air[j])
                };
                self.transported[i] = read(a)
                    .lerp(read(a + 1), f.x)
                    .lerp(read(a + n).lerp(read(a + n + 1), f.x), f.y);
            }
        }
        for (i, v) in self.transported.iter().enumerate() {
            if self.depth[i] > 0. {
                self.height[i] = v.x;
                self.last[i] = v.y;
                self.air[i] = v.z;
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
        // Leave half a sample for snapping. Absorb around the actual
        // contact, so the four sides of the storage window cannot reflect
        // a moving square or cut through a wake as the window translates.
        let inv_radius_sq = (dx * (n as f32 * 0.5 - 1.)).powi(2).recip();
        let decay = 0.9925_f32.powf(s.damping_per_s / 1.8);

        self.drift.resize(n * n, Vec2::ZERO);
        for z in 0..n {
            let mut last_column = None;
            let mut drift = Vec2::ZERO;
            for x in 0..n {
                let i = z * n + x;
                let p = self.origin + Vec2::new(x as f32, z as f32) * dx;
                let r2 = p.distance_squared(c.point) * inv_radius_sq;
                let column = (r2 < 1.).then(|| grid.column_at(p.x, p.y)).flatten();
                let d = column.map_or(0., |j| grid.water.depth[j] + base_depth[j]);
                if d <= WET || x == 0 || z == 0 || x + 1 == n || z + 1 == n {
                    self.depth[i] = 0.;
                    self.last[i] = 0.;
                    self.air[i] = 0.;
                    self.height[i] = 0.;
                    continue;
                }
                let t = ((r2 - 0.42) / 0.58).clamp(0., 1.);
                let shore = ((d + 0.03) / 0.16).min(1.);
                self.fringe[i] = decay
                    * (1. - t * t * (3. - 2. * t))
                    * (0.52 + 0.48 * shore * shore * (3. - 2. * shore));
                self.depth[i] = d.min(0.6);
                let j = column.expect("wet sample has a water column");
                if last_column != column {
                    last_column = column;
                    drift = (level.base_velocity[j] + level.velocity(j)).clamp_length_max(5.);
                }
                self.drift[i] = drift;
                self.max_drift = self.max_drift.max(drift.abs().max_element());
            }
        }
        self.advect(dt);
        if moving {
            let vertical = (c.sole_y - prev.sole_y) / dt;
            let entering = prev.immersion <= WET && c.immersion > WET && vertical < -0.35;
            let gain = s.contact * (submerged / 0.06).min(1.);
            let velocity = (c.point - prev.point) / dt;
            if entering {
                self.impact(
                    c.point,
                    (-vertical * 0.32) * gain,
                    velocity.to_angle(),
                    true,
                );
            }
            self.body_pressure(c.point, c.radius, velocity, vertical, entering, gain);
        }
        self.propagate(1.48);
        for a in &mut self.air {
            *a *= 0.934;
        }
        self.lip.fill(0.);
        self.crests(dt);
        self.peak = 0.;
        let mut activity = 0.0_f32;
        for i in 0..n * n {
            let y = self.height[i];
            // Limit the visible crest without feeding its nonlinear profile back into the solver.
            let margin = (self.fringe[i] / decay).min(1.);
            self.lip[i] = ((y / (1. + 2.8 * y.abs()) + self.lip[i]) * margin)
                .clamp(-0.8 * self.depth[i], 0.8 * self.depth[i]);
            self.peak = self.peak.max(self.lip[i].abs());
            activity = activity.max((y - self.last[i]).abs() * 6. + self.air[i] * 0.01);
        }
        self.advance_spray(grid, dt);
        if moving {
            self.trail(
                grid,
                c,
                (c.point - prev.point) / dt,
                (c.sole_y - prev.sole_y) / dt,
            );
        }
        self.step_us = start.elapsed().as_secs_f64() * 1e6;
        self.active = !self.spray.drops.is_empty()
            || !self.impacts.is_empty()
            || activity.max(self.peak) > 0.00005;
        if !self.active {
            self.height.fill(0.);
            self.last.fill(0.);
            self.air.fill(0.);
            self.peak = 0.;
        }
    }

    fn propagate(&mut self, speed: f32) {
        // dxu/wobble-fx waves.js advance(). Two fixed steps per physics tick.
        // Dry cells remain at rest. River advection transports both time levels.
        let n = self.side;
        let k = (speed * impact::DT / self.dx).powi(2);
        for _ in 0..2 {
            for i in n + 1..n * (n - 1) - 1 {
                if self.depth[i] <= 0. {
                    continue;
                }
                let y = &self.height;
                let sides = y[i - 1] + y[i + 1] + y[i - n] + y[i + n];
                let corners = y[i - n - 1] + y[i - n + 1] + y[i + n - 1] + y[i + n + 1];
                let laplace = (4. * sides + corners - 20. * y[i]) / 6.;
                self.last[i] = y[i] + self.fringe[i] * (y[i] - self.last[i] + k * laplace);
            }
            std::mem::swap(&mut self.height, &mut self.last);
        }
    }

    pub(crate) fn reading(&self, p: Vec2) -> serde_json::Value {
        let q = ((p - self.origin) / self.dx.max(MIN_CELL))
            .round()
            .as_ivec2();
        let inside = self.active && q.min_element() >= 0 && q.max_element() < self.side as i32;
        serde_json::json!({"resolution": self.side, "cell_m": self.dx, "active": self.active,
            "impacts":self.impacts.len(), "drops":self.spray.drops.len(), "step_us":self.step_us, "peak_m":self.peak, "height_m":inside.then(|| self.lip[q.y as usize*self.side+q.x as usize])})
    }

    pub(crate) fn drops(&self) -> &[drops::Drop] {
        &self.spray.drops
    }

    pub(crate) fn body(&self, offset: Vec2) -> [f32; 4] {
        let Some(c) = self.previous.filter(|c| c.immersion > WET) else {
            return [0.; 4];
        };
        let p = c.point - offset;
        [p.x, p.y, c.radius, 1.]
    }

    pub(crate) fn mapping(&self, offset: Vec2) -> [f32; 4] {
        if !self.active {
            return [0.; 4];
        }
        let corner = self.origin - offset;
        [corner.x, corner.y, self.dx, self.side as f32]
    }

    // The four channels match the pond's height, gradient and air field.
    pub(crate) fn samples(&self) -> Option<Vec<[u16; 4]>> {
        if !self.active {
            return None;
        }
        let n = self.side;
        let mut data = vec![[0u16; 4]; n * n];
        let pack = |x: f32| half::f16::from_f32(x).to_bits();
        for (i, sample) in data
            .iter_mut()
            .enumerate()
            .take(n * (n - 1) - 1)
            .skip(n + 1)
        {
            if self.depth[i] <= 0. {
                continue;
            }
            let slope =
                |step: usize| pack((self.lip[i + step] - self.lip[i - step]) / (2. * self.dx));
            *sample = [
                pack(self.lip[i]),
                slope(1usize),
                slope(n),
                pack(self.air[i] * self.fringe[i]),
            ];
        }
        Some(data)
    }
}
