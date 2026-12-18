//! Loose material: soil and water lifted from the ground as grains, which
//! fall, pile, slide, flow and slosh until they settle back into the columns.
//!
//! Grains are spheres of one radius solved by position-based dynamics: each
//! substep predicts positions under gravity, then pushes overlapping grains
//! apart (shared by mass), holds them out of solid shapes and the ground, and
//! takes friction from the tangential slip of every contact. Soil grains
//! carry their material's friction; water grains slip and share velocity
//! with their neighbours (viscosity). Every pass reads the last positions and
//! writes new ones, so the threads always reach the same result.
use glam::Vec3;
use rayon::prelude::*;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// Scene version that adds loose material.
pub const LOOSE_VERSION: u32 = 158;
pub const MAX_GRAINS: u32 = 100_000;
/// Kind of a water grain (soil grains use their material's index).
pub const WATER: u16 = u16::MAX;
/// Grains move at most this fast, m/s.
const MAX_SPEED: f32 = 40.;

/// Loose material settings of an earthwork document.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Loose {
    /// Grain radius, m. Each grain stands for a cube of loose material
    /// 2·radius on a side.
    #[serde(default = "radius")]
    pub radius: f32,
    /// Most grains alive; past it, cut material stays a number in the tool.
    #[serde(default = "capacity")]
    pub capacity: u32,
    /// Solver substeps per tick, 1..16.
    #[serde(default = "substeps")]
    pub substeps: u32,
    /// Contact passes per substep, 1..8.
    #[serde(default = "iterations")]
    pub iterations: u32,
    /// How much neighbouring water grains share their velocity per substep,
    /// 0..1: higher flows thicker.
    #[serde(default = "water_viscosity")]
    pub water_viscosity: f32,
    /// Water a soaked soil grain holds in its pores, as a share of its
    /// volume: mud cut from under water takes it from the water.
    #[serde(default = "pore_water")]
    pub pore_water: f32,
    /// Hours for soaked ground away from water to dry out.
    #[serde(default = "drying_hours")]
    pub drying_hours: f32,
    /// Grains resting on the ground this long become ground again, s;
    /// water grains join the water as soon as they touch it or the ground.
    #[serde(default = "settle_seconds")]
    pub settle_seconds: f32,
    /// A grain slower than this rests, m/s.
    #[serde(default = "rest_speed")]
    pub rest_speed: f32,
}
fn radius() -> f32 {
    0.08
}
fn capacity() -> u32 {
    20_000
}
fn substeps() -> u32 {
    4
}
fn iterations() -> u32 {
    2
}
fn water_viscosity() -> f32 {
    0.08
}
fn pore_water() -> f32 {
    0.3
}
fn drying_hours() -> f32 {
    6.
}
fn settle_seconds() -> f32 {
    0.3
}
fn rest_speed() -> f32 {
    0.25
}
impl Default for Loose {
    fn default() -> Self {
        Self {
            radius: radius(),
            capacity: capacity(),
            substeps: substeps(),
            iterations: iterations(),
            water_viscosity: water_viscosity(),
            pore_water: pore_water(),
            drying_hours: drying_hours(),
            settle_seconds: settle_seconds(),
            rest_speed: rest_speed(),
        }
    }
}
impl Loose {
    pub fn validate(&self) -> bool {
        (0.03..=0.5).contains(&self.radius)
            && (1..=MAX_GRAINS).contains(&self.capacity)
            && (1..=16).contains(&self.substeps)
            && (1..=8).contains(&self.iterations)
            && (0. ..=1.).contains(&self.water_viscosity)
            && (0.001..=10_000.).contains(&self.drying_hours)
            && (0. ..=0.6).contains(&self.pore_water)
            && (0. ..=60.).contains(&self.settle_seconds)
            && (0. ..=5.).contains(&self.rest_speed)
    }
    /// Loose volume one grain stands for, m³.
    pub fn grain_volume(&self) -> f32 {
        (2. * self.radius).powi(3)
    }
}

/// How one kind of grain behaves.
#[derive(Debug, Clone, Copy)]
pub struct Kind {
    /// kg/m³ of the loose material.
    pub density: f32,
    /// Friction coefficient of its contacts.
    pub friction: f32,
    pub cohesion: f32,
}

/// What a grain touched during the last tick.
pub const TOUCHED_GROUND: u8 = 1;
pub const TOUCHED_BODY: u8 = 2;
pub const IN_WATER: u8 = 4;
/// Touching a body, or touching grains that are (a load in a bucket).
pub const HELD: u8 = 8;
/// Grains per parallel task at least: a few hundred grains run on one
/// thread, where splitting them costs more than it saves.
const PAR_MIN: usize = 512;
/// Most speed a substep's pushes may add to a grain, m/s: overlap from a
/// rising floor is resolved without launching grains.
const MAX_PUSH_SPEED: f32 = 0.5;

/// The grains alive.
#[derive(Clone, Default, Serialize, Deserialize)]
pub struct Grains {
    pub x: Vec<Vec3>,
    /// Render-only displacement from the hollow back to the cutting lip.
    #[serde(skip)]
    pub entry: Vec<Vec3>,
    pub v: Vec<Vec3>,
    /// Material index, or [`WATER`].
    pub kind: Vec<u16>,
    /// Water held in the soil, 0..1.
    pub moisture: Vec<f32>,
    /// Water carried in the soil's pores, m³ (taken from the sites' water
    /// when the grain was cut; given back when it settles).
    #[serde(default)]
    pub pore: Vec<f32>,
    /// Cubic metres of each liquid carried by water grains and wet soil.
    /// Absent until the first grain carrying an additive is picked up.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(crate) liquids: Vec<[f32; super::water::mix::MAX_LIQUIDS]>,
    /// Ticks spent resting on the ground.
    pub rest: Vec<u16>,
    /// What each touched last tick (`TOUCHED_*`, `IN_WATER`).
    pub flags: Vec<u8>,
    pub spawned_total: u64,
    pub settled_total: u64,
}

impl Grains {
    pub fn len(&self) -> usize {
        self.x.len()
    }
    pub fn is_empty(&self) -> bool {
        self.x.is_empty()
    }
    pub fn push(&mut self, x: Vec3, v: Vec3, kind: u16, moisture: f32, pore: f32) {
        self.x.push(x);
        self.entry.push(Vec3::ZERO);
        self.v.push(v);
        self.kind.push(kind);
        self.moisture.push(moisture);
        self.pore.push(pore);
        if !self.liquids.is_empty() {
            self.liquids.push(Default::default());
        }
        self.rest.push(0);
        self.flags.push(0);
        self.spawned_total += 1;
    }
    pub(crate) fn carry_liquids(&mut self, contents: [f32; super::water::mix::MAX_LIQUIDS]) {
        if contents.iter().any(|v| *v > 0.) {
            self.liquids.resize(self.x.len(), Default::default());
            *self.liquids.last_mut().unwrap() = contents;
        }
    }

    pub(crate) fn parcel(&self, i: usize) -> &[f32] {
        self.liquids.get(i).map_or(&[], |v| v.as_slice())
    }

    /// Whether every per-grain list has one entry per grain (a saved set
    /// from before `pore` gets none carried).
    pub fn fit(&mut self) -> bool {
        let n = self.x.len();
        self.entry.resize(n, Vec3::ZERO);
        if self.pore.is_empty() {
            self.pore.resize(n, 0.);
        }
        (self.liquids.is_empty() || self.liquids.len() == n)
            && self.pore.len() == n
            && self.pore.iter().all(|p| p.is_finite() && *p >= 0.)
            && [
                self.v.len(),
                self.kind.len(),
                self.moisture.len(),
                self.rest.len(),
                self.flags.len(),
            ]
            .iter()
            .all(|&l| l == n)
    }

    pub(crate) fn fits_document(&mut self, document: &super::Document) -> bool {
        self.len() <= document.loose.map_or(0, |s| s.capacity as usize)
            && self.fit()
            && self.liquids.iter().enumerate().all(|(i, parts)| {
                let volume = if self.kind[i] == WATER {
                    document.loose.map_or(0., |s| s.grain_volume())
                } else {
                    self.pore[i]
                };
                super::water::mix::valid_parcel(parts, volume, document)
            })
            && self
                .kind
                .iter()
                .all(|&k| k == WATER || (k as usize) < document.materials.len())
    }
    /// Removes the grains marked, keeping the order of the rest.
    pub fn remove(&mut self, gone: &[bool]) {
        let mut k = 0;
        for (i, &dead) in gone.iter().enumerate() {
            if dead {
                continue;
            }
            self.x[k] = self.x[i];
            self.entry[k] = self.entry[i];
            self.v[k] = self.v[i];
            self.kind[k] = self.kind[i];
            self.moisture[k] = self.moisture[i];
            self.pore[k] = self.pore[i];
            if !self.liquids.is_empty() {
                self.liquids[k] = self.liquids[i];
            }
            self.rest[k] = self.rest[i];
            self.flags[k] = self.flags[i];
            k += 1;
        }
        for v in [&mut self.x, &mut self.v, &mut self.entry] {
            v.truncate(k);
        }
        self.kind.truncate(k);
        self.moisture.truncate(k);
        self.pore.truncate(k);
        self.liquids.truncate(k);
        self.rest.truncate(k);
        self.flags.truncate(k);
    }
}

/// A solid shape's hold on a grain: push it out `depth` along `normal`.
#[derive(Debug, Clone, Copy)]
pub struct Contact {
    pub normal: Vec3,
    pub depth: f32,
    /// Velocity of the surface at the contact.
    pub velocity: Vec3,
    pub friction: f32,
    /// Index of the moving body that takes the reaction, if any.
    pub body: Option<u32>,
}

/// What grains meet besides each other.
pub trait Surroundings: Sync {
    /// The deepest contact of a sphere at `p` with solid shapes (not the
    /// ground of the sites).
    fn contact(&self, p: Vec3, radius: f32) -> Option<Contact>;
    /// Ground height and water surface (world Y) at (x, z), where a site is.
    fn ground(&self, x: f32, z: f32) -> Option<(f32, f32)>;
}

/// Impulse to apply to a body at a point, N·s.
pub struct Reaction {
    pub body: u32,
    pub impulse: Vec3,
    pub point: Vec3,
}

/// Neighbour search: grains sorted by the cell they are in.
struct Cells {
    size: f32,
    order: Vec<u32>,
    ranges: std::collections::HashMap<(i32, i32, i32), (u32, u32)>,
}
impl Cells {
    fn new(p: &[Vec3], size: f32) -> Self {
        let key = |v: Vec3| {
            let c = (v / size).floor();
            (c.x as i32, c.y as i32, c.z as i32)
        };
        let mut keyed: Vec<((i32, i32, i32), u32)> = p
            .iter()
            .enumerate()
            .map(|(i, &v)| (key(v), i as u32))
            .collect();
        keyed.sort_unstable();
        let mut ranges = std::collections::HashMap::with_capacity(keyed.len() / 2 + 1);
        let mut start = 0;
        for i in 1..=keyed.len() {
            if i == keyed.len() || keyed[i].0 != keyed[start].0 {
                ranges.insert(keyed[start].0, (start as u32, i as u32));
                start = i;
            }
        }
        Self {
            size,
            order: keyed.into_iter().map(|k| k.1).collect(),
            ranges,
        }
    }
    fn around(&self, v: Vec3, mut f: impl FnMut(usize)) {
        let c = (v / self.size).floor();
        let (x, y, z) = (c.x as i32, c.y as i32, c.z as i32);
        for dz in -1..=1 {
            for dy in -1..=1 {
                for dx in -1..=1 {
                    if let Some(&(a, b)) = self.ranges.get(&(x + dx, y + dy, z + dz)) {
                        for &j in &self.order[a as usize..b as usize] {
                            f(j as usize);
                        }
                    }
                }
            }
        }
    }
}

/// A grain's new position, what it touched and the body that held it.
type Pushed = (Vec3, u8, Option<(u32, Vec3)>);

/// Above this moisture soil is mud: it slips and flows like thick water.
pub const MUD: f32 = 0.8;

/// Friction of soil at a moisture: damp soil holds together (up to 1.7
/// times as steep at 0.6), past that it turns to mud and slips (a quarter
/// of its dry friction when soaked).
pub fn wet_friction(mu: f32, moisture: f32) -> f32 {
    let m = moisture.clamp(0., 1.);
    if m <= 0.6 {
        mu * (1. + 0.7 * m / 0.6)
    } else {
        mu * (1.7 - 1.45 * (m - 0.6) / 0.4)
    }
}

/// A column's water reach per column of distance: ground beside water is
/// damp, fading with distance (capillary rise in a bank).
const SHORE: f32 = 0.7;

/// Ground moisture over `dt` seconds: soaked under water, damp beside it
/// (fading by [`SHORE`] per column), drying elsewhere over `drying_hours`.
/// Columns whose look changed are marked for remeshing.
pub fn soak(grid: &mut super::Grid, s: &Loose, dt: f32) {
    let (nx, nz) = (grid.nx, grid.nz);
    let old = grid.moisture.clone();
    if grid.water.is_dry() && old.iter().all(|m| *m == 0.) {
        return;
    }
    let dry = dt / (s.drying_hours * 3600.);
    for k in 0..nz {
        for i in 0..nx {
            let c = k * nx + i;
            let mut m = if grid.water_depth(c) > 0.005 {
                1.
            } else {
                let mut near: f32 = 0.;
                if i > 0 {
                    near = near.max(old[c - 1]);
                }
                if i + 1 < nx {
                    near = near.max(old[c + 1]);
                }
                if k > 0 {
                    near = near.max(old[c - nx]);
                }
                if k + 1 < nz {
                    near = near.max(old[c + nx]);
                }
                (near * SHORE).max(old[c] - dry)
            };
            m = m.clamp(0., 1.);
            if m != old[c] {
                grid.moisture[c] = m;
                if (m * 8.).floor() != (old[c] * 8.).floor() {
                    grid.remesh(c);
                }
            }
        }
    }
}

/// Slip `rel` reduced by friction over a contact of depth `pen`: all of it
/// while it is under the friction's reach, by that reach beyond.
fn friction(rel: Vec3, normal: Vec3, pen: f32, mu: f32) -> Vec3 {
    let t = rel - normal * rel.dot(normal);
    let len = t.length();
    if len < 1e-9 {
        return Vec3::ZERO;
    }
    let reach = mu * pen;
    if len <= reach { -t } else { -t * (reach / len) }
}

/// Advances the grains one tick of `dt` seconds. Returns the reactions on
/// moving bodies (each grain's push on what holds it).
pub fn step(
    g: &mut Grains,
    s: &Loose,
    kinds: &[Kind],
    water: Kind,
    gravity: Vec3,
    env: &impl Surroundings,
    dt: f32,
) -> Vec<Reaction> {
    let n = g.len();
    if n == 0 {
        return Vec::new();
    }
    let r = s.radius;
    let h = dt / s.substeps as f32;
    let kind = |k: u16| if k == WATER { water } else { kinds[k as usize] };
    let volume = s.grain_volume();
    let displaced_mass = water.density * volume;
    let mass: Vec<f32> = g
        .kind
        .iter()
        .zip(&g.pore)
        .map(|(&k, &pore)| kind(k).density * volume + pore * water.density)
        .collect();
    // Soil friction at each grain's moisture; mud flows like water.
    let mu: Vec<f32> = (0..n)
        .map(|i| {
            if g.kind[i] == WATER {
                0.
            } else {
                wet_friction(kinds[g.kind[i] as usize].friction, g.moisture[i])
            }
        })
        .collect();
    let liquid: Vec<bool> = (0..n)
        .map(|i| g.kind[i] == WATER || g.moisture[i] > MUD)
        .collect();
    let mut flags = vec![0u8; n];
    // Per body: impulse, and the impulse-weighted sum of points.
    let mut held_by: std::collections::BTreeMap<u32, (Vec3, Vec3, f32)> = Default::default();
    for _ in 0..s.substeps {
        // Overlap left from the last substep is pushed out of the start
        // positions too, so resolving it adds no speed (a pile does not
        // fizz).
        {
            let cells = Cells::new(&g.x, 2.5 * r);
            let x = &g.x;
            let fixed: Vec<Vec3> = (0..n)
                .into_par_iter()
                .with_min_len(PAR_MIN)
                .map(|i| {
                    let wi = 1. / mass[i];
                    let (mut d, mut count) = (Vec3::ZERO, 0u32);
                    cells.around(x[i], |j| {
                        let e = x[i] - x[j];
                        let dist2 = e.length_squared();
                        if j == i || dist2 >= 4. * r * r || dist2 < 1e-12 {
                            return;
                        }
                        let dist = dist2.sqrt();
                        d += e / dist * (2. * r - dist) * (wi / (wi + 1. / mass[j]));
                        count += 1;
                    });
                    x[i] + d / count.max(1) as f32
                })
                .collect();
            g.x = fixed;
        }
        let start = g.x.clone();
        // Gravity, with buoyancy and drag where a grain is under the
        // sites' water.
        g.v = (0..n)
            .into_par_iter()
            .with_min_len(PAR_MIN)
            .map(|i| {
                let v = g.v[i];
                let wet = env
                    .ground(g.x[i].x, g.x[i].z)
                    .is_some_and(|(ground, top)| top > ground && g.x[i].y < top);
                if wet {
                    (v + gravity * (1. - displaced_mass / mass[i]) * h) * (1. - 4. * h).max(0.)
                } else {
                    v + gravity * h
                }
            })
            .collect();
        let mut p: Vec<Vec3> = (0..n).map(|i| g.x[i] + g.v[i] * h).collect();
        let cells = Cells::new(&p, 2.5 * r);
        for _ in 0..s.iterations {
            let pushed: Vec<Pushed> = (0..n)
                .into_par_iter()
                .with_min_len(PAR_MIN)
                .map(|i| {
                    let (pi, xi) = (p[i], start[i]);
                    let wi = 1. / mass[i];
                    let mut d = Vec3::ZERO;
                    let mut count = 0u32;
                    cells.around(pi, |j| {
                        if j == i {
                            return;
                        }
                        let e = pi - p[j];
                        let dist2 = e.length_squared();
                        if dist2 >= 4. * r * r {
                            // Short tensile bonds. Damp grains bind more
                            // strongly until saturated. A fast separation
                            // or a gap over 0.4 radii breaks the clod.
                            if dist2 < 5.76 * r * r && g.kind[i] == g.kind[j] && g.kind[i] != WATER
                            {
                                let strength = kinds[g.kind[i] as usize].cohesion;
                                let wet = (g.moisture[i] + g.moisture[j]) * 0.5;
                                let bond = strength * (1. + 4. * wet) * (1. - wet);
                                let dist = dist2.sqrt();
                                let gap = dist - 2. * r;
                                let speed = (g.v[i] - g.v[j]).dot(e) / dist;
                                if bond > 0. && speed < (bond * 0.8 * r).sqrt() {
                                    let pull = gap.min(bond * h * h / s.iterations as f32);
                                    d -= e * (pull / dist * wi / (wi + 1. / mass[j]));
                                    count += 1;
                                }
                            }
                            return;
                        }
                        if dist2 < 1e-12 {
                            return;
                        }
                        let dist = dist2.sqrt();
                        let normal = e / dist;
                        let pen = 2. * r - dist;
                        let share = wi / (wi + 1. / mass[j]);
                        let mu = mu[i].min(mu[j]);
                        let rel = (pi - xi) - (p[j] - start[j]);
                        d += (normal * pen + friction(rel, normal, pen, mu)) * share;
                        count += 1;
                    });
                    if count > 1 {
                        // Spread over the contacts.
                        d /= count as f32;
                    }
                    let mut q = pi + d;
                    let mut f = 0u8;
                    // The ground of the sites, and their water.
                    if let Some((ground, top)) = env.ground(q.x, q.z) {
                        if top > ground && q.y < top {
                            f |= IN_WATER;
                        }
                        let pen = ground + r - q.y;
                        if pen > 0. {
                            let normal = Vec3::Y;
                            let rel = q - xi;
                            q += normal * pen + friction(rel, normal, pen, mu[i]);
                            f |= TOUCHED_GROUND;
                        }
                    }
                    // Solid shapes: bodies, scene colliders, terrain.
                    let mut held = None;
                    if let Some(c) = env.contact(q, r) {
                        let rel = (q - xi) - c.velocity * h;
                        let mu = if g.kind[i] == WATER {
                            0.05
                        } else {
                            mu[i].min(c.friction)
                        };
                        let push = c.normal * c.depth + friction(rel, c.normal, c.depth, mu);
                        q += push;
                        f |= if c.body.is_some() {
                            TOUCHED_BODY
                        } else {
                            TOUCHED_GROUND
                        };
                        if let Some(b) = c.body {
                            held = Some((b, -push * (mass[i] / h)));
                        }
                    }
                    (q, f, held)
                })
                .collect();
            for (i, (q, f, held)) in pushed.into_iter().enumerate() {
                p[i] = q;
                flags[i] |= f;
                if let Some((body, impulse)) = held {
                    let e = held_by.entry(body).or_default();
                    let w = impulse.length();
                    e.0 += impulse;
                    e.1 += q * w;
                    e.2 += w;
                }
            }
        }
        // Velocities from the moves, then water viscosity.
        let free = &g.v;
        let mut v: Vec<Vec3> = (0..n)
            .into_par_iter()
            .with_min_len(PAR_MIN)
            .map(|i| {
                let v = (p[i] - start[i]) / h;
                let len = v.length();
                let cap = (free[i].length() + MAX_PUSH_SPEED).min(MAX_SPEED);
                if len > cap { v * (cap / len) } else { v }
            })
            .collect();
        if s.water_viscosity > 0. {
            let c = s.water_viscosity;
            let base = v.clone();
            v.par_iter_mut()
                .with_min_len(PAR_MIN)
                .enumerate()
                .for_each(|(i, vi)| {
                    if !liquid[i] {
                        return;
                    }
                    let (mut sum, mut weight) = (Vec3::ZERO, 0.);
                    cells.around(p[i], |j| {
                        if j == i || !liquid[j] {
                            return;
                        }
                        let dist = p[i].distance(p[j]);
                        if dist < 2.5 * r {
                            let w = 1. - dist / (2.5 * r);
                            sum += (base[j] - base[i]) * w;
                            weight += w;
                        }
                    });
                    if weight > 0. {
                        *vi += sum * (c / weight.max(1.));
                    }
                });
        }
        g.x = p;
        g.v = v;
    }
    // A load: grains off the ground linked through contacts to a grain
    // touching a body (a grain on the ground leaning on a body is not).
    let cells = Cells::new(&g.x, 2.5 * r);
    let off_ground = |f: u8| f & TOUCHED_GROUND == 0;
    let mut queue: Vec<usize> = (0..n)
        .filter(|&i| flags[i] & TOUCHED_BODY != 0 && off_ground(flags[i]))
        .collect();
    for &i in &queue {
        flags[i] |= HELD;
    }
    while let Some(i) = queue.pop() {
        let x = &g.x;
        let mut next = Vec::new();
        cells.around(x[i], |j| {
            if flags[j] & HELD == 0
                && off_ground(flags[j])
                && x[i].distance_squared(x[j]) < 4.4 * r * r
            {
                next.push(j);
            }
        });
        for j in next {
            if flags[j] & HELD == 0 {
                flags[j] |= HELD;
                queue.push(j);
            }
        }
    }
    // Soil touching water, or under the sites' water, soaks it up
    // (soaked through in about two seconds).
    let soaked: Vec<f32> = (0..n)
        .into_par_iter()
        .with_min_len(PAR_MIN)
        .map(|i| {
            let m = g.moisture[i];
            if g.kind[i] == WATER || m >= 1. {
                return m;
            }
            let mut wet = flags[i] & IN_WATER != 0;
            cells.around(g.x[i], |j| {
                wet |= g.kind[j] == WATER && g.x[i].distance_squared(g.x[j]) < 4.8 * r * r;
            });
            if wet { (m + 0.5 * dt).min(1.) } else { m }
        })
        .collect();
    g.moisture = soaked;
    g.flags = flags;
    held_by
        .into_iter()
        .map(|(body, (impulse, points, w))| Reaction {
            body,
            impulse,
            point: if w > 0. { points / w } else { Vec3::ZERO },
        })
        .collect()
}
