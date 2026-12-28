//! World-locked near-field corrections. The analytic atmosphere is immutable.
//! Overlapping requests share tiles and a single sample budget. Rows are
//! identical for CPU probes, grass and the fine optical transport of mist.
use super::*;
use crate::fluids::BodySample;
use glam::{Vec2, Vec3, Vec3Swizzles, Vec4};
use std::collections::{BTreeMap, HashMap};

const TILE: f32 = 2.;
const TABLE: usize = 1024;
const MAX_TILES: usize = 256;
const MAX_CELLS: usize = 16384;
pub(crate) const ROWS: usize = TABLE + 2 * MAX_CELLS;
type Key = (i32, i32);
type Row = [f32; 4];

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct Profile {
    pub interfere: bool,
    pub refine: bool,
    pub spacing_m: f32,
    pub radius_m: f32,
    pub resistance: f32,
    pub priority: u8,
}
impl Default for Profile {
    fn default() -> Self {
        Self {
            interfere: true,
            refine: true,
            spacing_m: 0.2,
            radius_m: 2.,
            resistance: 1.,
            priority: 4,
        }
    }
}
impl Profile {
    fn resolution(self) -> usize {
        if !self.refine {
            2
        } else if self.spacing_m <= 0.1 {
            20
        } else if self.spacing_m <= 0.2 {
            10
        } else if self.spacing_m <= 0.5 {
            4
        } else {
            2
        }
    }
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct Settings {
    pub enabled: bool,
    pub budget: usize,
    pub hz: u32,
    pub reach_m: f32,
    pub persistence_s: f32,
    pub player: Profile,
    pub dynamic: Profile,
    pub tree: Profile,
    pub fixed: Profile,
    pub objects: BTreeMap<String, Profile>,
}
impl Default for Settings {
    fn default() -> Self {
        Self {
            enabled: true,
            budget: 12288,
            hz: 20,
            reach_m: 32.,
            persistence_s: 1.,
            player: Profile {
                spacing_m: 0.1,
                priority: 8,
                ..Default::default()
            },
            dynamic: Profile::default(),
            tree: Profile {
                spacing_m: 0.5,
                radius_m: 3.,
                priority: 1,
                resistance: 0.83,
                ..Default::default()
            },
            fixed: Profile {
                spacing_m: 0.5,
                radius_m: 3.,
                priority: 2,
                ..Default::default()
            },
            objects: Default::default(),
        }
    }
}
impl Settings {
    pub(crate) fn validate(&self) -> Result<()> {
        if !(512..=MAX_CELLS).contains(&self.budget)
            || !matches!(self.hz, 5 | 10 | 15 | 20 | 30)
            || !(4. ..=96.).contains(&self.reach_m)
            || !(0.1..=6.).contains(&self.persistence_s)
            || self.objects.len() > 4096
            || self.objects.keys().any(|k| k.is_empty() || k.len() > 256)
            || [&self.player, &self.dynamic, &self.tree, &self.fixed]
                .into_iter()
                .chain(self.objects.values())
                .any(|p| {
                    !(0.1..=1.).contains(&p.spacing_m)
                        || !(0.5..=8.).contains(&p.radius_m)
                        || !(0. ..=1.).contains(&p.resistance)
                })
        {
            return Err(invalid(
                "Wind refinement needs bounded radii, spacing, resistance, frequency and budget",
            ));
        }
        Ok(())
    }
}
fn key(p: Vec2) -> Key {
    let c = (p / TILE).floor().as_ivec2();
    (c.x, c.y)
}
fn origin(k: Key) -> Vec2 {
    Vec2::new(k.0 as f32, k.1 as f32) * TILE
}
fn hash(k: Key) -> usize {
    ((k.0 as u32).wrapping_mul(73856093) ^ (k.1 as u32).wrapping_mul(19349663)) as usize % TABLE
}
#[derive(Default, Clone)]
pub(crate) struct Atlas {
    pub rows: Vec<Row>,
    keys: Vec<Key>,
}
impl Atlas {
    pub fn bounds(&self) -> Row {
        let mut lo = Vec2::splat(f32::MAX);
        let mut hi = -lo;
        for &k in &self.keys {
            lo = lo.min(origin(k));
            hi = hi.max(origin(k) + TILE);
        }
        [lo.x, lo.y, hi.x, hi.y]
    }
    pub fn wake_cells(&self) -> usize {
        self.rows
            .get(TABLE..)
            .unwrap_or_default()
            .chunks_exact(2)
            .filter(|r| r[1][2].abs() > 0.025)
            .count()
    }
    fn address(&self, k: Key) -> Option<(usize, usize)> {
        if self.rows.is_empty() {
            return None;
        }
        let mut i = hash(k);
        for _ in 0..=MAX_TILES {
            let [x, z, offset, n] = self.rows[i];
            if n == 0. {
                return None;
            }
            if x == k.0 as f32 && z == k.1 as f32 {
                return Some((offset as usize, n as usize));
            }
            i = (i + 1) % TABLE;
        }
        None
    }
    fn allocate(&mut self, k: Key, n: usize) -> usize {
        let mut i = hash(k);
        while self.rows[i][3] != 0. {
            i = (i + 1) % TABLE;
        }
        let start = self.rows.len();
        self.rows[i] = [k.0 as f32, k.1 as f32, start as f32, n as f32];
        self.keys.push(k);
        self.rows.resize(start + 2 * (n + 1) * (n + 1), [0.; 4]);
        start
    }
    // Horizontal nodes include both borders. Each column carries one
    // height envelope for near-ground interference.
    fn read(&self, p: Vec2) -> [Vec4; 2] {
        let k = key(p);
        let Some((base, n)) = self.address(k) else {
            return [Vec4::ZERO; 2];
        };
        let v = ((p - origin(k)) * (n as f32 / TILE)).clamp(Vec2::ZERO, Vec2::splat(n as f32));
        let a = v.as_uvec2().min(glam::UVec2::splat(n as u32 - 1));
        let t = v - a.as_vec2();
        let i = base + 2 * (a.x as usize + (n + 1) * a.y as usize);
        let row = |j: usize| Vec4::from(self.rows[j]).lerp(self.rows[j + 2].into(), t.x);
        std::array::from_fn(|c| row(i + c).lerp(row(i + c + 2 * (n + 1)), t.y))
    }
    pub(crate) fn delta(&self, p: DVec3) -> DVec3 {
        let [v, w] = self.read(p.as_vec3().xz());
        v.truncate().as_dvec3() * (1. - ((p.y - v.w as f64).abs() - w.w as f64) * 2.).clamp(0., 1.)
    }
}
#[derive(Clone, Copy)]
struct Obstacle {
    p: Vec3,
    half: Vec3,
    profile: Profile,
    velocity: Vec2,
    motion: Vec2,
    round: bool,
    moving_body: bool,
}
#[derive(Default)]
struct Request {
    n: usize,
    priority: u8,
    bodies: smallvec::SmallVec<[usize; 4]>,
}
#[derive(Default)]
pub(crate) struct State {
    pub config: Option<Arc<Settings>>,
    pub atlas: Arc<Atlas>,
    pub bodies: Vec<BodySample>,
    pub tick: Option<u64>,
    pub last_ms: f64,
    pub peak_ms: f64,
    pub cells: usize,
    pub limited: usize,
    pub contributors: usize,
    pub focus: Vec3,
    pub environment: std::sync::Weak<crate::planet::environment::State>,
    pub revision: Option<u64>,
    fixed: HashMap<Key, Vec<Obstacle>>,
    last: BTreeMap<String, (Option<crate::identity::Reference>, Vec3)>,
    spare: Arc<Atlas>,
}
impl State {
    pub fn report(&self) -> serde_json::Value {
        serde_json::json!({"tick":self.tick,"cells":self.cells,"tiles":self.atlas.keys.len(),"limited_tiles":self.limited,
            "contributors":self.contributors,"last_ms":self.last_ms,"peak_ms":self.peak_ms,"focus":self.focus,
            "spacing_m":[0.1,0.2,0.5,1.0],"tile_m":TILE,"bytes":self.atlas.rows.len()*16})
    }
    pub fn clear_static(&mut self) {
        self.fixed.clear();
    }
    pub fn fixed(&mut self, p: Vec3, half: Vec3, profile: Profile, round: bool) {
        if !profile.interfere && !profile.refine {
            return;
        }
        let o = Obstacle {
            p,
            half,
            profile,
            velocity: Vec2::ZERO,
            motion: Vec2::ZERO,
            round,
            moving_body: false,
        };
        let k = key(p.xz() / 8.);
        self.fixed.entry(k).or_default().push(o);
    }
    pub fn advance(&mut self, cfg: &Settings, field: &CompiledField, tick: u64, focus: Vec3) {
        let dt = self
            .tick
            .map_or(0., |last| tick.saturating_sub(last) as f32 / 60.)
            .min(0.2);
        self.tick = Some(tick);
        self.focus = focus;
        let ambient = field.at_time(tick as f64 / 60.);
        let mut objects = Vec::new();
        let mut next = BTreeMap::new();
        for b in &self.bodies {
            let profile = cfg.objects.get(&b.id).copied().unwrap_or(if b.player {
                cfg.player
            } else {
                cfg.dynamic
            });
            if (!profile.interfere && !profile.refine)
                || b.center.distance_squared(focus) > cfg.reach_m.powi(2)
            {
                continue;
            }
            let motion = self
                .last
                .get(&b.id)
                .filter(|(id, p)| {
                    *id == b.instance && b.center.distance_squared(*p) < 9. && dt > 0.
                })
                .map_or(Vec2::ZERO, |(_, p)| (b.center - *p).xz());
            let velocity = if dt > 0. {
                motion / dt
            } else {
                b.velocity.xz()
            };
            objects.push(Obstacle {
                p: b.center,
                half: b.half,
                profile,
                velocity: velocity.clamp_length_max(24.),
                motion,
                round: true,
                moving_body: true,
            });
            next.insert(b.id.clone(), (b.instance, b.center));
        }
        self.last = next;
        let range = Vec2::splat(cfg.reach_m + 8.);
        let lo = key((focus.xz() - range) / 8.);
        let hi = key((focus.xz() + range) / 8.);
        if !field.is_calm() {
            for x in lo.0..=hi.0 {
                for z in lo.1..=hi.1 {
                    if let Some(group) = self.fixed.get(&(x, z)) {
                        objects.extend(group.iter().filter(|o| {
                            o.p.xz().distance_squared(focus.xz())
                                <= (cfg.reach_m + o.half.x.max(o.half.z)).powi(2)
                        }));
                    }
                }
            }
        }
        let distance = |p: Vec2| p.distance_squared(focus.xz());
        objects.sort_by(|a, b| {
            b.profile
                .priority
                .cmp(&a.profile.priority)
                .then_with(|| distance(a.p.xz()).total_cmp(&distance(b.p.xz())))
        });
        objects.truncate(128);
        self.contributors = objects.len();
        let mut requests = HashMap::<Key, Request>::new();
        let mut forcing = Vec::with_capacity(objects.len());
        for (i, o) in objects.iter().enumerate() {
            let air = ambient.sample(o.p.as_dvec3()).as_vec3().xz();
            forcing.push(air);
            let radius = Vec2::splat(o.profile.radius_m) + o.half.xz().min(Vec2::splat(6.));
            let lo = key(o.p.xz() - radius);
            let hi = key(o.p.xz() + radius);
            for x in lo.0..=hi.0 {
                for z in lo.1..=hi.1 {
                    let k = (x, z);
                    let d = (o.p.xz() - origin(k) - 1.).abs() - 1. - o.half.xz();
                    if d.max(Vec2::ZERO).length_squared() > o.profile.radius_m.powi(2) {
                        continue;
                    }
                    let r = requests.entry(k).or_default();
                    r.n = r.n.max(o.profile.resolution());
                    r.priority = r.priority.max(o.profile.priority);
                    if r.bodies.len() < 12 {
                        r.bodies.push(i);
                    }
                }
            }
        }
        // Retain vacated tiles in world space. Old motion can outlive its source.
        for &k in &self.atlas.keys {
            if requests.contains_key(&k) {
                continue;
            }
            let Some((base, n)) = self.atlas.address(k) else {
                continue;
            };
            if self.atlas.rows[base..base + 2 * (n + 1) * (n + 1)]
                .chunks_exact(2)
                .any(|r| r[1][2].abs() > 0.015 || r[0][0].abs() + r[0][2].abs() > 0.03)
            {
                requests.insert(
                    k,
                    Request {
                        n: n.min(10),
                        ..Default::default()
                    },
                );
            }
        }
        let mut order: Vec<_> = requests.into_iter().collect();
        order.sort_unstable_by(|(ka, a), (kb, b)| {
            b.priority
                .cmp(&a.priority)
                .then_with(|| distance(origin(*ka) + 1.).total_cmp(&distance(origin(*kb) + 1.)))
                .then(ka.cmp(kb))
        });
        self.limited = 0;
        self.cells = 0;
        if Arc::strong_count(&self.spare) > 1 {
            self.spare = Arc::default();
        }
        let atlas = Arc::make_mut(&mut self.spare);
        atlas.rows.clear();
        atlas.keys.clear();
        atlas.rows.resize(TABLE, [0.; 4]);
        let decay = (-dt / cfg.persistence_s).exp();
        let inertia = if dt == 0. { 0. } else { (-dt * 12.).exp() };
        for (k, request) in order {
            let mut n = request.n;
            while self.cells + (n + 1) * (n + 1) > cfg.budget && n > 2 {
                n = match n {
                    20 => 10,
                    10 => 4,
                    _ => 2,
                };
            }
            if n != request.n
                || atlas.keys.len() >= MAX_TILES
                || self.cells + (n + 1) * (n + 1) > cfg.budget
            {
                self.limited += 1;
            }
            if atlas.keys.len() >= MAX_TILES || self.cells + (n + 1) * (n + 1) > cfg.budget {
                continue;
            }
            self.cells += (n + 1) * (n + 1);
            let base = atlas.allocate(k, n);
            let old = self.atlas.address(k).filter(|(_, size)| *size == n);
            for y in 0..=n {
                for x in 0..=n {
                    let pos = origin(k) + Vec2::new(x as f32, y as f32) * (TILE / n as f32);
                    let idx = 2 * (y * (n + 1) + x);
                    let [v, w] = if let Some((j, _)) = old {
                        [
                            Vec4::from(self.atlas.rows[j + idx]),
                            Vec4::from(self.atlas.rows[j + idx + 1]),
                        ]
                    } else {
                        self.atlas.read(pos)
                    };
                    let mut delta = Vec2::new(v.x, v.z) * decay * decay;
                    // Only advect disturbed columns. Backtracing in wind metres can
                    // cross a tile edge or a resolution change without a reset.
                    let history = if w.z.abs() > 0.01 && dt > 0. {
                        let drift = ambient.uniform_flow().as_vec3().xz() * 0.12 + delta * 0.35;
                        self.atlas.read(pos - drift * dt)[1]
                    } else {
                        w
                    };
                    let mut offset = Vec2::new(history.x, history.y) * decay;
                    let mut pressure = history.z * decay;
                    let mut center = v.w;
                    let mut height = w.w;
                    let mut strongest = 0.;
                    let mut force = Vec2::ZERO;
                    let mut clear = 0f32;
                    let mut pile = 0f32;
                    for &i in &request.bodies {
                        let o = objects[i];
                        if !o.profile.interfere {
                            continue;
                        }
                        let air = forcing[i];
                        let rel = o.velocity - air;
                        let speed = rel.length();
                        let dir = rel.normalize_or_zero();
                        let side = Vec2::new(-dir.y, dir.x);
                        let d = pos - o.p.xz();
                        let t =
                            (-d.dot(o.motion) / o.motion.length_squared().max(1e-6)).clamp(0., 1.);
                        let d = d + o.motion * t;
                        let r = o.half.x.max(o.half.z).clamp(0.12, 3.);
                        let gap = if o.round {
                            d.length() - r
                        } else {
                            (d.abs() - o.half.xz()).max(Vec2::ZERO).length()
                        };
                        if gap >= o.profile.radius_m {
                            continue;
                        }
                        let radial = d.normalize_or_zero();
                        let side_dot = side.dot(radial);
                        let front = dir.dot(radial);
                        let strength =
                            o.profile.resistance * (1. - gap.max(0.) / o.profile.radius_m).powi(2);
                        let core = if o.round {
                            (0.60 - gap / (r * 1.15)).clamp(0., 1.)
                        } else {
                            (1. - gap / 0.5).clamp(0., 1.)
                        };
                        let flank = (1. - (gap / r - 0.85).abs()).max(0.);
                        let bend = side * side_dot * (0.68 + 0.25 * front)
                            + dir * (0.54 - 0.88 * side_dot * side_dot);
                        let local = rel * core + bend * speed * (1. - core);
                        force += local * strength;
                        let weight = strength * (0.1 + speed);
                        if weight > strongest {
                            strongest = weight;
                            center = o.p.y;
                            height = o.half.y.max(0.12);
                        }
                        if o.moving_body {
                            clear = clear.max(core * strength);
                            pile = pile.max(flank * strength * (speed / 4.).min(1.));
                        }
                    }
                    if strongest > 0. {
                        delta = delta.lerp(force.clamp_length_max(32.), 1. - inertia);
                        pressure = (pressure * (1. - clear * 0.45) + pile * 0.26 - clear * 0.98)
                            .clamp(-0.98, 0.76);
                    }
                    offset = (offset + delta * dt).clamp_length_max(0.86);
                    atlas.rows[base + idx] = [delta.x, 0., delta.y, center];
                    atlas.rows[base + idx + 1] = [offset.x, offset.y, pressure, height];
                }
            }
        }
        if atlas.keys.is_empty() {
            atlas.rows.clear();
        }
        std::mem::swap(&mut self.spare, &mut self.atlas);
    }
}
