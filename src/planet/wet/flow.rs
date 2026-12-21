//! The planet supplies terrain, weather and camera coordinates. Earthwork
//! owns retention, the connected water grids and all exchanged volumes.
use super::{Anchor, HALF, N, SIDE, SPACING, Site, Surfaces, World};
use crate::earthwork::{
    water::{
        self, Water,
        regional::{Inventory, Level, RATIO, xy},
    },
    weather::intercept,
};
use glam::{DVec3, IVec2, Vec2, Vec3};
use std::collections::HashMap;

pub(super) const LEVELS: usize = 5;
pub(super) type Atlas = [[u32; 4]; N * LEVELS / 4];

pub(super) struct Flow {
    pub levels: Vec<Level>,
    params: Water,
    // Translation of the short-lived render anchor in lattice metres.
    pub offset: Vec2,
    pub waves: water::waves::Field,
    parked: HashMap<IVec2, Inventory>,
    background: Inventory,
    pub atlas: Box<Atlas>,
    pub totals: Totals,
    surface: Vec<crate::render::Vertex>,
}
#[derive(Default, Clone, Copy, serde::Serialize)]
pub(super) struct Totals {
    last_remap_residual_m3: f64,
    initial_m3: f64,
    input_m3: f64,
    inflow_m3: [f64; LEVELS - 1],
    outflow_m3: [f64; LEVELS - 1],
    evaporation_m3: f64,
    pub surface_m3: f64,
    pub soil_m3: f64,
    canopy_m3: f64,
    parked_m3: f64,
    residual_m3: f64,
    step_ms: f64,
}
fn two(levels: &mut [Level], l: usize) -> (&mut Level, &mut Level) {
    let (a, b) = levels.split_at_mut(l + 1);
    (&mut a[l], &mut b[0])
}
fn stock(s: Inventory) -> f64 {
    s.liquid + s.stores.soil + s.stores.canopy + s.stores.remainder
}
fn inventory(levels: &[Level]) -> f64 {
    levels
        .iter()
        .map(|l| {
            let area = f64::from(l.grid.cell).powi(2);
            (0..N)
                .filter(|&i| l.active[i])
                .map(|i| stock(l.inventory(i)) * area)
                .sum::<f64>()
        })
        .sum()
}
impl Flow {
    pub fn new() -> Self {
        Self {
            levels: Vec::new(),
            surface: Vec::new(),
            params: Water {
                damping: 0.85,
                ..Default::default()
            },
            offset: Vec2::ZERO,
            waves: Default::default(),
            parked: HashMap::new(),
            background: Inventory::default(),
            atlas: Box::new([[0; 4]; N * LEVELS / 4]),
            totals: Totals::default(),
        }
    }
    pub fn shift(&mut self, delta: Vec2) {
        self.offset = ((self.offset + delta) / (SPACING * 4.)).round() * (SPACING * 4.);
    }
    pub fn rebuild(&mut self, world: &World, anchor: Anchor, origin: Vec2, cells: &[Site]) {
        let centre = origin + self.offset + Vec2::splat(HALF);
        let mut old = std::mem::take(&mut self.levels);
        let mut expected = inventory(&old);
        // Merge shadowed parents only during transfers. Never step both.
        for l in 1..old.len() {
            let (fine, outer) = two(&mut old, l - 1);
            fine.merge(outer);
        }
        for l in 0..LEVELS {
            let spacing = SPACING * RATIO.pow(l as u32) as f32;
            let start = (centre / (spacing * RATIO as f32)).round().as_ivec2() * RATIO
                - IVec2::splat(SIDE as i32 / 2);
            let mut next = Level::new(start, spacing, &self.params);
            for i in 0..N {
                let p = start + xy(i);
                let prior = old.get(l).and_then(|o| o.index(p).map(|j| (o, j)));
                let bed = if l == 0 && cells[i].height.is_finite() {
                    cells[i].height + anchor.pose.altitude_meters as f32
                } else if let Some((o, j)) = prior {
                    o.grid.columns[j].height
                } else {
                    let pos = next.centre(i) - self.offset;
                    let (unit, _) = anchor.unproject(Vec3::new(pos.x, 0., pos.y).as_dvec3());
                    world.sampler.height(unit) as f32
                };
                next.grid.columns[i].height = bed;
                if let Some((o, j)) = prior {
                    next.inherit(i, o, j);
                } else if l == LEVELS - 1 {
                    let arriving = self.parked.remove(&p).unwrap_or(self.background);
                    expected += stock(arriving) * f64::from(spacing).powi(2);
                    next.assign(i, arriving);
                } else if l == 0 && old.is_empty() {
                    next.grid.water.depth[i] = cells[i].film.pool_mm * 0.001;
                }
            }
            if let Some(inner) = self.levels.last_mut() {
                inner.connect(&mut next);
            }
            self.levels.push(next);
        }
        if let Some(last) = old.last() {
            let outer = self.levels.last().unwrap();
            for i in 0..N {
                let p = last.start + xy(i);
                if outer.index(p).is_none() {
                    let leaving = last.inventory(i);
                    expected -= stock(leaving) * f64::from(last.grid.cell).powi(2);
                    self.parked.insert(p, leaving);
                }
            }
            for l in (0..LEVELS - 1).rev() {
                let (fine, outer) = two(&mut self.levels, l);
                for j in 0..N {
                    let p = outer.start + xy(j);
                    if !outer.active[j] && old[l].index(p * RATIO).is_none() {
                        fine.refine(p, outer, j);
                    }
                }
                outer.clear_holes();
            }
            water::regional::reconcile(&old, &mut self.levels);
            self.totals.last_remap_residual_m3 = inventory(&self.levels) - expected;
        }
    }
    pub fn sample(&self, p: Vec2) -> Option<(&Level, usize)> {
        let q = p + self.offset;
        self.levels.iter().find_map(|l| {
            l.index((q / l.grid.cell).floor().as_ivec2())
                .map(|i| (l, i))
        })
    }
    pub fn mapping(&self) -> [[f32; 4]; LEVELS] {
        std::array::from_fn(|l| {
            let level = &self.levels[l];
            let p = level.start.as_vec2() * level.grid.cell - self.offset;
            [p.x, p.y, level.grid.cell, 1.]
        })
    }
}

struct Shower<'a> {
    settings: &'a Surfaces,
    rain: f64,
    dt: f64,
    evaporation: f64,
}
impl Shower<'_> {
    fn deposit(&self, s: &mut Inventory, melt: f64, cover: f64) -> f64 {
        let canopy = &mut s.stores.canopy;
        let drip = intercept(
            canopy,
            self.rain,
            cover,
            self.settings.canopy_storage_mm * cover * 0.001,
            self.settings.canopy_drip_mm_h * self.dt / 3_600_000.,
        );
        let water = s.liquid + s.stores.remainder + self.rain + drip + melt;
        s.stores.remainder = 0.;
        let mut free =
            self.settings
                .soil_storage
                .exchange(&mut s.stores.soil, water.max(0.), self.dt);
        // One atmospheric budget. After standing water, the soil can dry.
        let evaporated = free.min(self.evaporation);
        free -= evaporated;
        let dry = s.stores.soil.min(self.evaporation - evaporated);
        s.stores.soil -= dry;
        s.liquid = free;
        dry + evaporated
    }
}
impl Flow {
    pub fn advance(
        &mut self,
        cells: &mut [Site],
        centre: Vec2,
        melt: &[f64; N],
        open_melt: f64,
        rain: f64,
        dt: f64,
        loss: f32,
        body: Option<(Vec3, f32)>,
        s: &Surfaces,
    ) {
        let started = std::time::Instant::now();
        let mut t = Totals {
            last_remap_residual_m3: self.totals.last_remap_residual_m3,
            ..Totals::default()
        };
        let shower = Shower {
            settings: s,
            rain,
            dt,
            evaporation: f64::from(loss) * dt / 3_600_000.,
        };
        shower.deposit(&mut self.background, open_melt, 0.);
        let outer_area = f64::from(self.levels.last().unwrap().grid.cell).powi(2);
        for parked in self.parked.values_mut() {
            shower.deposit(parked, open_melt, 0.);
            t.parked_m3 += stock(*parked) * outer_area;
        }
        let mut wet = false;
        for (l, level) in self.levels.iter_mut().enumerate() {
            let area = f64::from(level.grid.cell).powi(2);
            for i in 0..N {
                if !level.active[i] {
                    continue;
                }
                let (water, cover) = if l == 0 {
                    (
                        melt[i],
                        f64::from((1. - cells[i].exposure) * s.interception),
                    )
                } else {
                    (open_melt, 0.)
                };
                let mut col = level.inventory(i);
                t.initial_m3 += stock(col) * area;
                t.input_m3 += (rain + water) * area;
                t.evaporation_m3 += shower.deposit(&mut col, water, cover) * area;
                level.assign(i, col);
                wet |= level.grid.water.depth[i] > water::WET;
            }
        }
        // Offline doses retain a bounded settle budget. Normal gameplay
        // advances each connected face once per physical substep.
        let settle = dt.min(4.) as f32;
        if settle > 0. && wet {
            let steps = (settle / 0.1).ceil() as usize;
            let h = settle / steps as f32;
            let feet = body.map(|(p, r)| (p + Vec3::new(self.offset.x, 0., self.offset.y), r));
            for _ in 0..steps {
                for l in 0..LEVELS - 1 {
                    let (fine, outer) = two(&mut self.levels, l);
                    let [enter, exit] = fine.exchange(outer, h, self.params.damping);
                    t.inflow_m3[l] += enter;
                    t.outflow_m3[l] += exit;
                }
                water::waves::displace_feet(&mut self.levels[0].grid, feet, s.waves.contact);
                for level in &mut self.levels {
                    level.step(&self.params, h);
                }
            }
        } else if !wet {
            self.levels[0].grid.water.excluded.fill(0.);
        }
        for level in &mut self.levels {
            level.record_faces();
        }
        for l in 0..LEVELS - 1 {
            let (fine, outer) = two(&mut self.levels, l);
            fine.record_links(outer);
        }
        for (l, level) in self.levels.iter().enumerate() {
            let area = f64::from(level.grid.cell).powi(2);
            for i in 0..N {
                if !level.active[i] {
                    continue;
                }
                let col = level.inventory(i);
                t.surface_m3 += (col.liquid + col.stores.remainder) * area;
                t.soil_m3 += col.stores.soil * area;
                t.canopy_m3 += col.stores.canopy * area;
                if l == 0 {
                    cells[i].film.pool_mm = level.grid.water.depth[i] * 1000.;
                }
                let vel = level.velocity(i);
                let speed = if col.liquid > f64::from(water::WET) {
                    vel.clamp_length_max(4.)
                } else {
                    Vec2::ZERO
                };
                let depth = (col.liquid * 1000.) as f32;
                let encode = |v: f32| (v * 31. + 128.).round() as u8;
                let saturation =
                    (col.stores.soil * 1000. / s.soil_storage.capacity_mm.max(0.001)).min(1.);
                let pixel = u32::from_le_bytes([
                    (saturation * 255.) as u8,
                    encode(speed.x),
                    encode(speed.y),
                    ((depth / (depth + 3.)) * 255.).round() as u8,
                ]);
                self.atlas[(l * N + i) / 4][i % 4] = pixel;
            }
        }
        // Downsample the inner footprint for seamless filtering across
        // each resolution transition. This pass has no physical inventory.
        for l in 1..LEVELS {
            let inner = &self.levels[l - 1];
            let outer = &self.levels[l];
            for i in 0..N {
                if outer.active[i] {
                    continue;
                }
                let j = inner.index((outer.start + xy(i)) * RATIO).unwrap();
                let mut sum = [0u32; 4];
                for z in 0..4 {
                    for x in 0..4 {
                        let k = (l - 1) * N + j + z * SIDE + x;
                        let bytes = self.atlas[k / 4][k % 4].to_le_bytes();
                        for c in 0..4 {
                            sum[c] += u32::from(bytes[c]);
                        }
                    }
                }
                self.atlas[(l * N + i) / 4][i % 4] =
                    u32::from_le_bytes(sum.map(|v| ((v + 8) / 16) as u8));
            }
        }
        self.surface.clear();
        let mut previous = 0..0;
        const SHEETS: usize = 3;
        for l in (0..SHEETS).rev() {
            let level = &self.levels[l];
            let sheet = water::regional::Sheet {
                centre: centre + self.offset,
                threshold: level.grid.cell * 0.025,
                outermost: l + 1 == SHEETS,
            };
            let start = self.surface.len();
            let mut vertices = if level.grid.water.depth.iter().any(|d| *d > sheet.threshold) {
                water::surface_vertices(&level.grid, 0, 0, &self.params, Some(sheet))
            } else {
                Vec::new()
            };
            water::regional::stitch(level, &mut vertices, &mut self.surface[previous]);
            self.surface.extend(vertices);
            previous = start..self.surface.len();
        }
        for v in &mut self.surface {
            v.position[0] -= self.offset.x;
            v.position[2] -= self.offset.y;
        }
        t.residual_m3 =
            t.initial_m3 + t.input_m3 - t.evaporation_m3 - t.surface_m3 - t.soil_m3 - t.canopy_m3;
        t.step_ms = started.elapsed().as_secs_f64() * 1000.;
        self.totals = t;
    }
}

impl Flow {
    pub fn draw(
        &self,
        anchor: Anchor,
        current: Anchor,
        out: &mut Vec<crate::render_earthwork::Chunk>,
    ) {
        if self.surface.is_empty() {
            return;
        }
        let q = anchor.rotation_to(current);
        let offset = anchor.origin_in(current);
        let mut vertices = self.surface.clone();
        for v in &mut vertices {
            let mut p = DVec3::from(v.position.map(f64::from));
            p.y -= anchor.pose.altitude_meters;
            v.position = (q * p + offset).as_vec3().to_array();
            v.rest_position = v.position;
            v.normal = (q * DVec3::from(v.normal.map(f64::from)))
                .as_vec3()
                .to_array();
        }
        use std::sync::atomic::{AtomicU64, Ordering};
        static REVISION: AtomicU64 = AtomicU64::new(1);
        out.push(crate::render_earthwork::Chunk {
            key: crate::render_earthwork::WATER | (1 << 61),
            revision: REVISION.fetch_add(1, Ordering::Relaxed),
            level: 0,
            centre: Vec3::ZERO,
            vertices: std::sync::Arc::new(vertices),
        });
    }
}
