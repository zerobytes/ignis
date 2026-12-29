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
// Keep the hydraulic boundaries outside the detail windows. A walk
// across a display tile normally changes only its read addresses.
const SIDES: [usize; LEVELS] = [96, 64, SIDE, SIDE, SIDE];
const SNAP: [i32; LEVELS] = [16, 8, RATIO, RATIO, RATIO];
const SHEETS: usize = 3;

fn start(centre: Vec2, spacing: f32, snap: i32, side: usize) -> IVec2 {
    (centre / (spacing * snap as f32)).round().as_ivec2() * snap - IVec2::splat(side as i32 / 2)
}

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
    pub grass: Box<super::GrassWater>,
    views: [IVec2; LEVELS],
    pub local_volume_l: f64,
    display: Vec<water::regional::View>,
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
    // Count actual hydraulic transfers separately from presentation shifts.
    remaps: u64,
    view_shifts: u64,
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
            (0..l.active.len())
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
            views: [IVec2::ZERO; LEVELS],
            local_volume_l: 0.,
            grass: Box::new([[[0; 4]; N / 4]; LEVELS]),
            display: Vec::new(),
            atlas: Box::new([[0; 4]; N * LEVELS / 4]),
            totals: Totals::default(),
        }
    }
    pub fn shift(&mut self, delta: Vec2) {
        self.offset = ((self.offset + delta) / (SPACING * 4.)).round() * (SPACING * 4.);
    }
    pub fn rebuild(&mut self, world: &World, anchor: Anchor, origin: Vec2, cells: &[Site]) {
        let centre = origin + self.offset + Vec2::splat(HALF);
        let spacing = |l: usize| SPACING * RATIO.pow(l as u32) as f32;
        let previous_views = self.views;
        self.views = std::array::from_fn(|l| start(centre, spacing(l), RATIO, SIDE));
        if !self.levels.is_empty() && previous_views != self.views {
            self.totals.view_shifts += 1;
        }
        let starts: [IVec2; LEVELS] =
            std::array::from_fn(|l| start(centre, spacing(l), SNAP[l], SIDES[l]));
        if self.levels.len() == LEVELS && self.levels.iter().zip(starts).all(|(a, b)| a.start == b)
        {
            return;
        }
        let (heights, _) = super::terrain_patch(
            world,
            anchor,
            starts[0].as_vec2() * SPACING - self.offset,
            SIDES[0],
        );
        let mut old = std::mem::take(&mut self.levels);
        let mut expected = inventory(&old);
        // Merge shadowed parents only during transfers. Never step both.
        for l in 1..old.len() {
            let (fine, outer) = two(&mut old, l - 1);
            fine.merge(outer);
        }
        for l in 0..LEVELS {
            let spacing = spacing(l);
            let start = starts[l];
            let mut next = Level::new(start, spacing, SIDES[l], &self.params);
            if old.is_empty() {
                self.display.push(water::regional::View::new(&next));
            }
            let local_heights = if l == 0 { heights.as_slice() } else { &[] };
            for i in 0..next.active.len() {
                let p = start + xy(i, SIDES[l]);
                let prior = old.get(l).and_then(|o| o.index(p).map(|j| (o, j)));
                // A change of collision LOD must never lift the bed of a
                // resident column. Sample each site only as it enters.
                let bed = if let Some((o, j)) = prior {
                    next.base_depth[i] = o.base_depth[j];
                    next.base_velocity[i] = o.base_velocity[j];
                    o.grid.columns[j].height
                } else if let Some(&height) = local_heights.get(i)
                    && height.is_finite()
                {
                    height + anchor.pose.altitude_meters as f32
                } else {
                    let pos = next.centre(i) - self.offset;
                    let (unit, _) = anchor.unproject(Vec3::new(pos.x, 0., pos.y).as_dvec3());
                    world.sampler.height(unit) as f32
                };
                // Baseflow is a fixed hydraulic datum, not a source re-injected
                // every time the player moves or a parent cell is split.
                next.grid.columns[i].height = bed;
                if prior.is_none() && let Some(map) = &world.sampler.hydro {
                    let pos = next.centre(i) - self.offset;
                    let (unit, _) = anchor.unproject(Vec3::new(pos.x, 0., pos.y).as_dvec3());
                    let base = map.water(unit, f64::from(bed));
                    let [x, z] = base.velocity_m_s;
                    let v = anchor.basis.transpose() * map.basis * DVec3::new(x, 0., z);
                    next.base_velocity[i] = Vec2::new(v.x as f32, v.z as f32);
                    next.base_depth[i] = base.depth_m as f32;
                    next.grid.columns[i].height += next.base_depth[i];
                }
                if let Some((o, j)) = prior {
                    next.inherit(i, o, j);
                } else if l == LEVELS - 1 {
                    let arriving = self.parked.remove(&p).unwrap_or(self.background);
                    expected += stock(arriving) * f64::from(spacing).powi(2);
                    next.assign(i, arriving);
                } else if l == 0
                    && old.is_empty()
                    && let Some(k) = patch_index(self.views[0], p)
                {
                    next.grid.water.depth[i] = cells[k].film.pool_mm * 0.001;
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
                let p = last.start + xy(i, SIDE);
                if outer.index(p).is_none() {
                    let leaving = last.inventory(i);
                    expected -= stock(leaving) * f64::from(last.grid.cell).powi(2);
                    self.parked.insert(p, leaving);
                }
            }
            for l in (0..LEVELS - 1).rev() {
                let (fine, outer) = two(&mut self.levels, l);
                for j in 0..outer.active.len() {
                    let p = outer.start + xy(j, outer.grid.nx);
                    if !outer.active[j] && old[l].index(p * RATIO).is_none() {
                        fine.refine(p, outer, j);
                    }
                }
                outer.clear_holes();
            }
            water::regional::reconcile(&old, &mut self.levels);
            self.totals.remaps += 1;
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
            let p = self.views[l].as_vec2() * level.grid.cell - self.offset;
            [p.x, p.y, level.grid.cell, 1.]
        })
    }
}

fn patch_index(start: IVec2, p: IVec2) -> Option<usize> {
    let d = p - start;
    (d.min_element() >= 0 && d.max_element() < SIDE as i32)
        .then(|| d.y as usize * SIDE + d.x as usize)
}

pub(super) struct Shower<'a> {
    settings: &'a Surfaces,
    rain: f64,
    dt: f64,
    evaporation: f64,
}
impl<'a> Shower<'a> {
    pub(super) fn new(settings: &'a Surfaces, rain: f64, dt: f64, loss: f32) -> Self {
        Self {
            settings,
            rain,
            dt,
            evaporation: f64::from(loss) * dt / 3_600_000.,
        }
    }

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
        body: Option<(Vec3, f32)>,
        shower: Shower<'_>,
    ) {
        let started = std::time::Instant::now();
        let mut t = Totals {
            last_remap_residual_m3: self.totals.last_remap_residual_m3,
            remaps: self.totals.remaps,
            view_shifts: self.totals.view_shifts,
            ..Totals::default()
        };
        let Shower {
            settings: s,
            rain,
            dt,
            ..
        } = shower;
        shower.deposit(&mut self.background, open_melt, 0.);
        let outer_area = f64::from(self.levels.last().unwrap().grid.cell).powi(2);
        for parked in self.parked.values_mut() {
            shower.deposit(parked, open_melt, 0.);
            t.parked_m3 += stock(*parked) * outer_area;
        }
        let mut wet = false;
        for (l, level) in self.levels.iter_mut().enumerate() {
            let area = f64::from(level.grid.cell).powi(2);
            for i in 0..level.active.len() {
                if !level.active[i] {
                    continue;
                }
                let (water, cover) = if l == 0
                    && let Some(k) = patch_index(self.views[0], level.start + xy(i, level.grid.nx))
                {
                    (
                        melt[k],
                        f64::from((1. - cells[k].exposure) * s.interception),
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
        for level in &self.levels {
            let area = f64::from(level.grid.cell).powi(2);
            for i in 0..level.active.len() {
                if !level.active[i] {
                    continue;
                }
                let col = level.inventory(i);
                t.surface_m3 += (col.liquid + col.stores.remainder) * area;
                t.soil_m3 += col.stores.soil * area;
                t.canopy_m3 += col.stores.canopy * area;
            }
        }
        self.local_volume_l = 0.;
        let fine = &self.levels[0];
        for (k, site) in cells.iter_mut().enumerate() {
            let i = fine.index(self.views[0] + xy(k, SIDE)).unwrap();
            site.film.pool_mm = fine.depth(i) * 1000.;
            self.local_volume_l +=
                f64::from(fine.depth(i)) * f64::from(SPACING).powi(2) * 1000.;
        }
        self.surface.clear();
        for (l, level) in self.levels.iter().enumerate() {
            let (inner, rest) = self.display.split_at_mut(l);
            let view = &mut rest[0];
            view.update(level, inner.last(), self.views[l]);
            let capacity = s.soil_storage.capacity_mm.max(0.001);
            for (i, cell) in cells[..N].iter().enumerate() {
                let sample = view.at(i);
                let j = level.index(self.views[l] + xy(i, SIDE)).unwrap();
                let speed = (sample.velocity + level.base_velocity[j]).clamp_length_max(4.);
                // The inner view shares the film lattice. Bed lighting and
                // grass immersion must retreat with the moving waterline.
                let base = if l == 0 {
                    cell.swash.unwrap_or(level.base_depth[j])
                } else {
                    level.base_depth[j]
                };
                let depth = (sample.depth + base) * 1000.;
                let encode = |v: f32| (v * 31. + 128.).round() as u8;
                let saturation = (sample.soil * 1000. / capacity as f32).min(1.);
                // Classify the column before the GPU blends it with dry banks
                // or another resolution. A permanent reach has its own surface.
                // Keep the full depth for bed lighting and plant immersion.
                let wetness = saturation.max((depth / 0.8).min(1.));
                let rain_only = level.base_depth[j] == 0. && sample.depth > water::WET;
                let pixel = u32::from_le_bytes([
                    (wetness * 127.).round() as u8 | (u8::from(rain_only) << 7),
                    encode(speed.x),
                    encode(speed.y),
                    ((depth / (depth + 3.)) * 255.).round() as u8,
                ]);
                self.atlas[(l * N + i) / 4][i % 4] = pixel;
                let mm = if depth > water::WET * 1000. {
                    depth.round().min(65535.) as u32
                } else {
                    0
                };
                self.grass[l][i / 4][i % 4] = mm | ((pixel & 0x00ffff00) << 8);
            }
        }
        if wet {
            for (view, level) in self.display[..SHEETS].iter_mut().zip(&self.levels) {
                view.mask_perennial(level);
            }
            water::regional::draw(
                &mut self.display[..SHEETS],
                centre + self.offset,
                &mut self.surface,
            );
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
            // Motion stays in the hydraulic chart used by the water shader.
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
