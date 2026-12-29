//! Shallow water over an earthwork site: a depth per column moved by the
//! virtual-pipe model (flux through the four faces, driven by differences in
//! surface height), so channels fill, dams hold and dug pits become ponds.
//! Only chunks with water, and their neighbours, are stepped.
use super::{CHUNK, Grid, Shape, Site, chunk_range, invalid};
use crate::model::Result;
use base64::Engine as _;
use rayon::prelude::*;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// Water deeper than this counts as wet, metres.
pub const WET: f32 = 1e-3;
/// A mesh is rebuilt when the depth somewhere in its chunk moved this much.
const MESH_STEP: f32 = 4e-3;
pub const MAX_SOURCES: usize = 16;
pub const HYDRAULICS_VERSION: u32 = 163;
mod hydraulics;
pub(crate) mod mix;
pub(crate) mod regional;
pub mod waves;
pub(crate) use hydraulics::displace;
pub use hydraulics::{Axis, Displacer, discharge, rates};
pub use mix::Liquid;
fn disabled(b: &bool) -> bool {
    !*b
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Water {
    /// Transported components of the total simulated depth.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub liquids: Vec<Liquid>,
    /// Draw the authored water surface once, without a simulated medium.
    #[serde(default, skip_serializing_if = "disabled")]
    pub visual_only: bool,
    /// Report a surface water balance for the last flow step.
    #[serde(default, skip_serializing_if = "disabled")]
    pub metering: bool,
    /// Local sphere proxies that exclude volume without adding water.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub displacers: Vec<Displacer>,
    /// Linear colour of shallow water and of deep water.
    #[serde(default = "shallow")]
    pub shallow_color: [f32; 3],
    #[serde(default = "deep")]
    pub deep_color: [f32; 3],
    /// Coverage of a thin sheet, 0..1; deeper water covers more.
    #[serde(default = "opacity")]
    pub opacity: f32,
    /// Depth over which the water turns opaque, metres.
    #[serde(default = "clarity")]
    pub clarity_m: f32,
    /// Fraction of flux kept from one step to the next (inertia), 0.5..1.
    #[serde(default = "damping")]
    pub damping: f32,
    /// Water lost to evaporation and soaking, millimetres per hour.
    #[serde(default)]
    pub evaporation_mm_h: f32,
    /// Water leaves through the site's outer edges instead of being held.
    #[serde(default)]
    pub open_edges: bool,
    /// Substeps per tick at most; the step shortens with depth for stability.
    #[serde(default = "substeps")]
    pub max_substeps: u32,
    /// Water meshes rebuilt per tick, over all sites.
    #[serde(default = "mesh_budget")]
    pub mesh_budget: u32,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub sources: Vec<Source>,
    /// How the water acts on what is in it, like a mechanics medium.
    #[serde(default)]
    pub medium: Medium,
    /// Flowing water wears the ground away, carries it and drops it where it
    /// slows (scene 151). Absent, the ground under water stays as it is.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub erosion: Option<Erosion>,
}

/// Erosion by flowing water. A flow carries up to `capacity` × speed ×
/// depth (depth capped at 1 m) of material; below that it picks up from the
/// ground, above it drops the excess.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(deny_unknown_fields, default)]
pub struct Erosion {
    /// Material carried per metre of depth per m/s of speed, metres.
    pub capacity: f32,
    /// Share of the missing load picked up per second.
    pub pickup_rate: f32,
    /// Share of the excess load dropped per second.
    pub settle_rate: f32,
    /// Hardest material the water wears away, 0..1.
    pub strength: f32,
    /// Ground worn per column per second at most, metres.
    pub max_rate_m_s: f32,
}

impl Default for Erosion {
    fn default() -> Self {
        Self {
            capacity: 0.02,
            pickup_rate: 0.5,
            settle_rate: 0.5,
            strength: 0.35,
            max_rate_m_s: 0.05,
        }
    }
}

/// The water as a medium: bodies, stones, ropes, characters, program
/// reactions and fields see it as they see a mechanics medium.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(deny_unknown_fields, default)]
pub struct Medium {
    /// Reported where media are named (reactions, events).
    pub id: String,
    /// Free labels; reactions and field rules match them ("water" puts out "fire").
    pub tags: Vec<String>,
    /// kg/m³.
    pub density: f32,
    pub drag_coefficient: f32,
    /// Angular velocity damping per second while submerged.
    pub angular_damping: f32,
    /// Fraction of a character's height under water when it floats at rest.
    pub character_float: f32,
    /// Walking speed lost when fully submerged, 0..1.
    pub character_slow: f32,
}

impl Default for Medium {
    fn default() -> Self {
        Self {
            id: "earthwork_water".into(),
            tags: vec!["water".into()],
            density: 1000.,
            drag_coefficient: 1.,
            angular_damping: 0.5,
            character_float: 0.8,
            character_slow: 0.5,
        }
    }
}

/// Water entering a site continuously: a spring, a pipe, rain on a disc.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Source {
    /// Positive sources can inject a named component. Drains take the mixture.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub liquid: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub site: Option<String>,
    /// Centre of the disc (x, z) the water falls on.
    pub centre: [f32; 2],
    pub radius: f32,
    /// Cubic metres per second; negative drains.
    pub rate: f32,
}

fn shallow() -> [f32; 3] {
    [0.05, 0.16, 0.2]
}
fn deep() -> [f32; 3] {
    [0.005, 0.03, 0.06]
}
fn opacity() -> f32 {
    0.3
}
fn clarity() -> f32 {
    2.5
}
fn damping() -> f32 {
    0.995
}
fn substeps() -> u32 {
    8
}
fn mesh_budget() -> u32 {
    16
}

impl Default for Water {
    fn default() -> Self {
        Self {
            liquids: Vec::new(),
            visual_only: false,
            metering: false,
            displacers: Vec::new(),
            shallow_color: shallow(),
            deep_color: deep(),
            opacity: opacity(),
            clarity_m: clarity(),
            damping: damping(),
            evaporation_mm_h: 0.,
            open_edges: false,
            max_substeps: substeps(),
            mesh_budget: mesh_budget(),
            sources: Vec::new(),
            medium: Medium::default(),
            erosion: None,
        }
    }
}

impl Water {
    pub fn uses_hydraulics(&self) -> bool {
        self.visual_only || self.metering || !self.displacers.is_empty()
    }
    pub fn validate(&self, sites: &[Site]) -> Result<()> {
        if self.liquids.len() > mix::MAX_LIQUIDS
            || self.liquids.iter().enumerate().any(|(i, l)| {
                !l.valid(sites)
                    || l.id == self.medium.id
                    || self.liquids[..i].iter().any(|a| a.id == l.id)
                    || (l.film && l.density >= self.medium.density)
            })
        {
            return Err(invalid(
                "Water supports up to 8 unique liquids. A floating film must be lighter than its carrier",
            ));
        }
        if self.visual_only && !self.liquids.is_empty() {
            return Err(invalid("Liquid mixtures require simulated water"));
        }
        if self.visual_only
            && (self.metering
                || self.erosion.is_some()
                || !self.sources.is_empty()
                || !self.displacers.is_empty()
                || self.open_edges
                || self.evaporation_mm_h != 0.)
        {
            return Err(invalid(
                "Visual water needs authored depths only. Remove sources, drains, evaporation, open edges, erosion, meters and displacers",
            ));
        }
        if self.displacers.len() > 32 || self.displacers.iter().any(|d| !d.valid(sites)) {
            return Err(invalid(
                "Water displacement needs up to 32 body spheres, valid site, finite offset and radius 0.05..10 m",
            ));
        }
        let colour = |c: &[f32; 3]| c.iter().all(|v| (0. ..=1.).contains(v));
        if !colour(&self.shallow_color)
            || !colour(&self.deep_color)
            || !(0.5..=1.).contains(&self.damping)
            || !(0. ..=1.).contains(&self.opacity)
            || !(0.05..=100.).contains(&self.clarity_m)
            || !(0. ..=1000.).contains(&self.evaporation_mm_h)
            || !(1..=32).contains(&self.max_substeps)
            || !(1..=1024).contains(&self.mesh_budget)
        {
            return Err(invalid(
                "Water: colours 0..1, damping 0.5..1, evaporation 0..1000 mm/h, 1..32 substeps, mesh budget 1..1024",
            ));
        }
        let m = &self.medium;
        if !super::valid_id(&m.id)
            || m.tags.len() > 16
            || !(1. ..=20_000.).contains(&m.density)
            || !(0. ..=100.).contains(&m.drag_coefficient)
            || !(0. ..=100.).contains(&m.angular_damping)
            || !(0. ..=1.).contains(&m.character_float)
            || !(0. ..=1.).contains(&m.character_slow)
        {
            return Err(invalid(
                "Water medium: valid id, up to 16 tags, density 1..20000, drag and damping 0..100, character fractions 0..1",
            ));
        }
        if let Some(e) = &self.erosion
            && !((0. ..=1.).contains(&e.capacity)
                && (0. ..=100.).contains(&e.pickup_rate)
                && (0. ..=100.).contains(&e.settle_rate)
                && (0. ..=1.).contains(&e.strength)
                && (0. ..=1.).contains(&e.max_rate_m_s))
        {
            return Err(invalid(
                "Erosion: capacity 0..1, rates 0..100 per second, strength 0..1, max rate 0..1 m/s",
            ));
        }
        if self.sources.len() > MAX_SOURCES {
            return Err(invalid("Water holds at most 16 sources"));
        }
        for s in &self.sources {
            if s.liquid
                .as_ref()
                .is_some_and(|id| s.rate <= 0. || !self.liquids.iter().any(|l| l.id == *id))
            {
                return Err(invalid(
                    "A named source requires a declared liquid and a positive rate",
                ));
            }
            if !s.centre.iter().all(|v| v.is_finite())
                || !(0.05..=200.).contains(&s.radius)
                || !(-1000. ..=1000.).contains(&s.rate)
            {
                return Err(invalid(
                    "Water source: finite centre, radius 0.05..200 m, rate -1000..1000 m³/s",
                ));
            }
            if let Some(id) = &s.site
                && !sites.iter().any(|x| &x.id == id)
            {
                return Err(invalid(format!("Unknown earthwork site `{id}`")));
            }
        }
        Ok(())
    }
}

/// Water state of one site.
#[derive(Debug, Clone, Default)]
pub struct Field {
    pub(crate) ids: Vec<String>,
    pub(crate) parts: Vec<Vec<f32>>,
    carrier: Vec<f32>,
    buffer: Vec<f32>,
    pub depth: Vec<f32>,
    pub(crate) excluded: Vec<f32>,
    pub(crate) balance: Option<hydraulics::Balance>,
    /// Outflow through +X, -X, +Z, -Z faces, m³/s.
    flux: Vec<[f32; 4]>,
    /// Depth the current mesh was built from.
    meshed: Vec<f32>,
    /// Allocated only for sites drawing cached water chunks. Regional
    /// views already resample the current on every hydraulic update.
    meshed_flow: Vec<glam::Vec2>,
    /// Chunks holding water or flux: stepped with their neighbours.
    pub wet: Vec<bool>,
    /// Chunks whose water mesh is out of date.
    pub stale: Vec<bool>,
    /// Chunks whose water differs from the document.
    pub changed: Vec<bool>,
    /// Last step: substeps run and cells stepped.
    pub substeps: u32,
    pub cells: usize,
    /// Last step: milliseconds in the flux and depth passes, and in all of it.
    pub solve_ms: f32,
    pub step_ms: f32,
    /// Material carried by the water per column (metres over the column)
    /// and which material it is; ground worn since the column was last
    /// marked for remeshing.
    pub sediment: Vec<f32>,
    pub(super) sediment_material: Vec<u8>,
    worn: Vec<f32>,
    /// Scratch for carrying sediment between columns.
    carry: Vec<f32>,
    carry_material: Vec<u8>,
    /// Since the site started: volume worn away and dropped, m³.
    pub eroded_m3: f64,
    pub deposited_m3: f64,
    pub erosion_ms: f32,
}

impl Field {
    pub fn new(site: &Site, nx: usize, nz: usize, chunks: usize) -> Result<Self> {
        Self::allocate(site, nx, nz, chunks, true, true, false)
    }

    pub(super) fn configured(
        site: &Site,
        nx: usize,
        nz: usize,
        chunks: usize,
        w: &Water,
    ) -> Result<Self> {
        let mut f = Self::allocate(
            site,
            nx,
            nz,
            chunks,
            !w.visual_only,
            w.erosion.is_some(),
            !w.displacers.is_empty(),
        )?;
        if !w.liquids.is_empty() {
            f.ids = w.liquids.iter().map(|l| l.id.clone()).collect();
            f.load_liquids(
                &w.liquids
                    .iter()
                    .map(|l| l.columns.get(&site.id).map(String::as_str))
                    .collect::<Vec<_>>(),
            )?;
        }
        Ok(f)
    }

    fn allocate(
        site: &Site,
        nx: usize,
        nz: usize,
        chunks: usize,
        flow: bool,
        erosion: bool,
        displacement: bool,
    ) -> Result<Self> {
        let cells = if flow { nx * nz } else { 0 };
        let chunks = if flow { chunks } else { 0 };
        let sediment = if erosion { cells } else { 0 };
        let mut f = Field {
            depth: vec![0.; nx * nz],
            excluded: vec![0.; if displacement { cells } else { 0 }],
            flux: vec![[0.; 4]; cells],
            meshed: vec![0.; cells],
            wet: vec![false; chunks],
            stale: vec![false; chunks],
            changed: vec![false; chunks],
            sediment: vec![0.; sediment],
            sediment_material: vec![0; sediment],
            worn: vec![0.; sediment],
            carry: vec![0.; sediment],
            carry_material: vec![0; sediment],
            ..Default::default()
        };
        for (key, data) in &site.water {
            let (cx, cz) = super::parse_key(key)
                .ok_or_else(|| invalid(format!("Site `{}`: bad water key `{key}`", site.id)))?;
            let depths = decode(site, cx, cz, data)?;
            let (x0, x1, z0, z1) = chunk_range(site.cells, cx, cz);
            let mut it = depths.into_iter();
            for k in z0..z1 {
                for i in x0..x1 {
                    f.depth[k * nx + i] = it.next().unwrap();
                }
            }
            if !flow {
                continue;
            }
            let chunks_x = nx.div_ceil(CHUNK);
            f.wet[cz * chunks_x + cx] = true;
            f.stale[cz * chunks_x + cx] = true;
        }
        Ok(f)
    }

    pub fn is_dry(&self) -> bool {
        !self.wet.iter().any(|w| *w)
    }
}

/// Marks the chunk of column `index` wet, stale and changed.
pub(super) fn touch(grid: &mut Grid, index: usize) {
    let (i, k) = (index % grid.nx, index / grid.nx);
    let c = (k / CHUNK) * grid.chunks_x + i / CHUNK;
    let w = &mut grid.water;
    w.wet[c] = true;
    w.stale[c] = true;
    w.changed[c] = true;
}

/// Adds `volume` m³ evenly over the columns within `radius` of (x, z);
/// a negative volume drains up to what is there. Returns the volume moved.
pub fn pour(grid: &mut Grid, x: f32, z: f32, radius: f32, volume: f32) -> f32 {
    pour_mix(grid, x, z, radius, volume, &[])
}

pub(crate) fn pour_named(
    grid: &mut Grid,
    x: f32,
    z: f32,
    radius: f32,
    volume: f32,
    id: Option<&str>,
) -> f32 {
    let Some(id) = id else {
        return pour(grid, x, z, radius, volume);
    };
    let Some(part) = grid.water.ids.iter().position(|v| v == id) else {
        return 0.;
    };
    let mut parcel = [0.; mix::MAX_LIQUIDS];
    parcel[part] = volume;
    pour_mix(grid, x, z, radius, volume, &parcel)
}

/// Component amounts are m³ in the same order as Water::liquids.
pub(crate) fn pour_mix(
    grid: &mut Grid,
    x: f32,
    z: f32,
    radius: f32,
    volume: f32,
    components: &[f32],
) -> f32 {
    if grid.water.flux.is_empty() {
        return 0.;
    }
    let (i0, i1, k0, k1) = grid.window(glam::Vec3::new(x, 0., z), radius);
    let mut cells = Vec::new();
    for k in k0..k1 {
        for i in i0..i1 {
            let (cx, cz) = grid.centre(i, k);
            if (cx - x).powi(2) + (cz - z).powi(2) <= radius * radius {
                cells.push(grid.index(i, k));
            }
        }
    }
    if cells.is_empty() {
        // A disc smaller than a column still lands on the column under it.
        let (lx, lz) = (
            (x - grid.origin.x) / grid.cell,
            (z - grid.origin.z) / grid.cell,
        );
        if lx < 0. || lz < 0. || lx >= grid.nx as f32 || lz >= grid.nz as f32 {
            return 0.;
        }
        cells.push(grid.index(lx as usize, lz as usize));
    }
    let area = grid.cell * grid.cell;
    let each = volume / (cells.len() as f32 * area);
    let mut moved = 0.;
    for &c in &cells {
        let before = grid.water.depth[c];
        let after = (before + each).max(0.);
        if after < before {
            grid.water.retain_fraction(c, after / before);
        } else if after > before && !components.is_empty() {
            for (layer, amount) in grid.water.parts.iter_mut().zip(components) {
                layer[c] += (after - before) * (amount / volume);
            }
        }
        grid.water.depth[c] = after;
        moved += (after - before) * area;
        touch(grid, c);
    }
    moved
}

/// Convert horizontal momentum and a fraction of vertical impact into
/// outward pipe flux. The normal water pass limits it to available depth.
pub(crate) fn impact(grid: &mut Grid, c: usize, v: glam::Vec3, volume: f32) {
    let outward = (-v.y).clamp(0., 15.) * 0.1;
    for (f, speed) in grid.water.flux[c].iter_mut().zip([v.x, -v.x, v.z, -v.z]) {
        *f += (speed + outward).max(0.) * volume / grid.cell;
    }
}

/// Removes the water inside `shape` (horizontal footprint, below its top).
pub fn drain(grid: &mut Grid, shape: &Shape) -> f32 {
    if grid.water.flux.is_empty() {
        return 0.;
    }
    let (i0, i1, k0, k1) = grid.window(shape.centre(), shape.reach());
    let area = grid.cell * grid.cell;
    let mut removed = 0.;
    for k in k0..k1 {
        for i in i0..i1 {
            let (x, z) = grid.centre(i, k);
            let Some((low, high)) = shape.span(x, z) else {
                continue;
            };
            let c = grid.index(i, k);
            let ground = grid.origin.y + grid.columns[c].height;
            // Clip in depth coordinates. Adding the water to a world height
            // and subtracting it again can overdraw a thin film by one ulp.
            let before = grid.water.depth[c];
            let cut = ((high - ground).min(before) - (low - ground).max(0.)).max(0.);
            let after = before - cut;
            if after < before {
                grid.water.retain_fraction(c, after / before);
                grid.water.depth[c] = after;
                removed += (before - after) * area;
                touch(grid, c);
            }
        }
    }
    removed
}

/// Advances the water of one site by `dt` seconds.
pub fn step(grid: &mut Grid, params: &Water, materials: &[super::Material], dt: f32) {
    step_columns(grid, params, materials, dt, None, None);
}

/// Covered parent columns have no local faces. The finer grid owns their
/// inventory and exchanges water across its perimeter separately.
fn step_columns(
    grid: &mut Grid,
    params: &Water,
    materials: &[super::Material],
    dt: f32,
    owned: Option<&[bool]>,
    shore_gravity: Option<f32>,
) {
    let gravity = shore_gravity.unwrap_or(9.81);
    let (nx, nz, cell) = (grid.nx, grid.nz, grid.cell);
    let (cxn, czn) = (grid.chunks_x, grid.chunks_z);
    let started = std::time::Instant::now();
    grid.water.substeps = 0;
    grid.water.solve_ms = 0.;
    grid.water.step_ms = 0.;
    if grid.water.is_dry() {
        grid.water.cells = 0;
        return;
    }
    // Chunks to step: wet ones and their neighbours.
    let mut active = vec![false; cxn * czn];
    for cz in 0..czn {
        for cx in 0..cxn {
            if grid.water.wet[cz * cxn + cx] {
                for dz in cz.saturating_sub(1)..(cz + 2).min(czn) {
                    for dx in cx.saturating_sub(1)..(cx + 2).min(cxn) {
                        active[dz * cxn + dx] = true;
                    }
                }
            }
        }
    }
    let ranges: Vec<(usize, usize, usize, usize)> = (0..cxn * czn)
        .filter(|&c| active[c])
        .map(|c| chunk_range([nx as u32, nz as u32], c % cxn, c / cxn))
        .collect();
    let deepest = ranges
        .iter()
        .flat_map(|&(x0, x1, z0, z1)| {
            let depth = &grid.water.depth;
            (z0..z1).flat_map(move |k| (x0..x1).map(move |i| depth[k * nx + i]))
        })
        .fold(0f32, f32::max);
    // Keep a wave under half a column per substep.
    let speed = (gravity * deepest.max(0.01)).sqrt();
    let substeps = ((dt * speed / (0.5 * cell)).ceil() as u32).clamp(1, params.max_substeps);
    let h = dt / substeps as f32;
    let area = cell * cell;
    let evaporate = params.evaporation_mm_h * 1e-3 / 3600. * h;
    // Active x spans per row, so both passes can run over bands of rows.
    let mut spans: Vec<Vec<(usize, usize)>> = vec![Vec::new(); nz];
    for &(x0, x1, z0, z1) in &ranges {
        for row in &mut spans[z0..z1] {
            row.push((x0, x1));
        }
    }
    let threads = if grid.water.cells > 20_000 {
        rayon::current_num_threads().min(8)
    } else {
        1
    };
    let band = nz.div_ceil(threads);
    let mut heights: Vec<f32> = grid.columns.iter().map(|c| c.height).collect();
    for (height, solid) in heights.iter_mut().zip(&grid.water.excluded) {
        *height += solid;
    }
    let open = params.open_edges;
    let damping = params.damping;
    let solving = std::time::Instant::now();
    for _ in 0..substeps {
        // Flux: every face pushes water toward lower surface.
        {
            let depth = &grid.water.depth;
            let (heights, spans) = (&heights, &spans);
            let parts = &grid.water.parts;
            let flux_pass = |k0: usize, rows: &mut [[f32; 4]]| {
                for (r, row) in rows.chunks_mut(nx).enumerate() {
                    let k = k0 + r;
                    for &(x0, x1) in &spans[k] {
                        for (i, slot) in row.iter_mut().enumerate().take(x1).skip(x0) {
                            let c = k * nx + i;
                            let d = depth[c];
                            // A film of WET stays: it wets the ground but does
                            // not flow, so a puddle does not spread forever.
                            if d <= WET || owned.is_some_and(|mask| !mask[c]) {
                                *slot = [0.; 4];
                                continue;
                            }
                            let surface = heights[c] + d;
                            let around = [
                                (i + 1 < nx).then(|| c + 1),
                                (i > 0).then(|| c - 1),
                                (k + 1 < nz).then(|| c + nx),
                                (k > 0).then(|| c - nx),
                            ];
                            let mut f = *slot;
                            let damping = if parts.is_empty() {
                                damping
                            } else {
                                damping.powf(mix::flow_viscosity(parts, c, d, params))
                            };
                            for (face, n) in around.into_iter().enumerate() {
                                let other = match n {
                                    Some(n) if owned.is_some_and(|mask| !mask[n]) => None,
                                    Some(n) => Some(heights[n] + depth[n]),
                                    None if open => Some(heights[c]),
                                    None => None,
                                };
                                f[face] = other.map_or(0., |o| {
                                    if let (Some(g), Some(j)) = (shore_gravity, n) {
                                        // The wetted face starts above the higher bed.
                                        // Even inherited momentum cannot cross a dry sill.
                                        let section = (surface - heights[c].max(heights[j])).max(0.);
                                        let limit = cell * section * (g * d).sqrt() * 2.;
                                        let momentum = f[face] * damping
                                            + h * g * section * (surface - o);
                                        momentum.clamp(0., limit)
                                    } else {
                                        (f[face] * damping + h * gravity * cell * (surface - o)).max(0.)
                                    }
                                });
                            }
                            // Never send out more than the column holds.
                            let out = (f[0] + f[1] + f[2] + f[3]) * h;
                            let held = (d - WET) * area;
                            if out > held {
                                let s = held / out;
                                for v in &mut f {
                                    *v *= s;
                                }
                            }
                            *slot = f;
                        }
                    }
                }
            };
            if threads > 1 {
                grid.water
                    .flux
                    .par_chunks_mut(band * nx)
                    .enumerate()
                    .for_each(|(b, rows)| flux_pass(b * band, rows));
            } else {
                flux_pass(0, &mut grid.water.flux);
            }
        }
        if !grid.water.parts.is_empty() {
            mix::advance(grid, params, h, &ranges);
        }
        // Depth: what flows in minus what flows out.
        let flux = &grid.water.flux;
        let spans = &spans;
        let depth_pass = |k0: usize, rows: &mut [f32]| {
            let mut cells = 0usize;
            let mut evaporated = 0_f64;
            for (r, row) in rows.chunks_mut(nx).enumerate() {
                let k = k0 + r;
                for &(x0, x1) in &spans[k] {
                    for (i, slot) in row.iter_mut().enumerate().take(x1).skip(x0) {
                        let c = k * nx + i;
                        let f = flux;
                        let inflow = if i > 0 { f[c - 1][0] } else { 0. }
                            + if i + 1 < nx { f[c + 1][1] } else { 0. }
                            + if k > 0 { f[c - nx][2] } else { 0. }
                            + if k + 1 < nz { f[c + nx][3] } else { 0. };
                        let outflow = f[c][0] + f[c][1] + f[c][2] + f[c][3];
                        if inflow == 0. && outflow == 0. && *slot <= 0. {
                            continue;
                        }
                        let available = *slot + h * (inflow - outflow) / area;
                        *slot = (available - evaporate).max(0.);
                        if evaporate > 0. && params.metering {
                            evaporated += f64::from(available.max(0.) - *slot) * f64::from(area);
                        }
                        cells += 1;
                    }
                }
            }
            (cells, evaporated)
        };
        let (cells, evaporated) = if threads > 1 {
            grid.water
                .depth
                .par_chunks_mut(band * nx)
                .enumerate()
                .map(|(b, rows)| depth_pass(b * band, rows))
                .reduce(|| (0, 0.), |(a, b), (c, d)| (a + c, b + d))
        } else {
            depth_pass(0, &mut grid.water.depth)
        };
        if let Some(balance) = grid.water.balance.as_mut() {
            balance.evaporation_m3 += evaporated;
            if open {
                let mut rate = 0_f64;
                for z in 0..nz {
                    rate += f64::from(flux[z * nx][1]) + f64::from(flux[z * nx + nx - 1][0]);
                }
                for x in 0..nx {
                    rate += f64::from(flux[x][3]) + f64::from(flux[(nz - 1) * nx + x][2]);
                }
                balance.boundary_m3 += rate * f64::from(h);
            }
        }
        if !grid.water.parts.is_empty() {
            for &(x0, x1, z0, z1) in &ranges {
                for z in z0..z1 {
                    for x in x0..x1 {
                        let c = x + z * nx;
                        let d = grid.water.depth[c];
                        let total = grid.water.parts.iter().map(|v| v[c]).sum::<f32>();
                        if total > d {
                            for v in &mut grid.water.parts {
                                v[c] *= d / total;
                            }
                        }
                    }
                }
            }
        }
        grid.water.cells = cells;
    }
    grid.water.substeps = substeps;
    grid.water.solve_ms = solving.elapsed().as_secs_f32() * 1000.;
    if let Some(e) = &params.erosion {
        let eroding = std::time::Instant::now();
        erode(grid, e, materials, &ranges, dt);
        grid.water.erosion_ms = eroding.elapsed().as_secs_f32() * 1000.;
    }
    // Wetness, and meshes and storage where the water moved.
    for (c, &(x0, x1, z0, z1)) in (0..cxn * czn).filter(|&c| active[c]).zip(&ranges) {
        let mut wet = false;
        let mut moved = false;
        let mut changed = false;
        for k in z0..z1 {
            for i in x0..x1 {
                let n = k * nx + i;
                let d = grid.water.depth[n];
                wet |= d > WET
                    || (evaporate > 0. && d > 0.)
                    || grid.water.flux[n].iter().any(|f| *f > 0.);
                let last = grid.water.meshed[n];
                if d <= WET && !grid.water.excluded.is_empty() {
                    grid.water.excluded[n] = 0.;
                }
                let head = d + grid.water.exclusion(n);
                changed |= head != last;
                if !moved && d > WET && !grid.water.meshed_flow.is_empty() {
                    let v = column_velocity(grid, n, i, k).clamp_length_max(5.);
                    moved |= v.distance_squared(grid.water.meshed_flow[n]) > 0.12 * 0.12;
                }
                moved |= (head - last).abs() > MESH_STEP || (d > WET) != (last > WET);
            }
        }
        let w = &mut grid.water;
        if w.wet[c] && !wet {
            // Dried out: the last mesh must go.
            w.stale[c] = true;
        }
        w.wet[c] = wet;
        w.stale[c] |= moved;
        // Baking must also keep changes below the visual threshold.
        w.changed[c] |= changed;
    }
    grid.water.step_ms = started.elapsed().as_secs_f32() * 1000.;
}

/// Mean water velocity in column `c` from the flux through its faces.
pub(crate) fn velocity(grid: &Grid, c: usize) -> glam::Vec2 {
    column_velocity(grid, c, c % grid.nx, c / grid.nx)
}

#[inline]
fn column_velocity(grid: &Grid, c: usize, i: usize, k: usize) -> glam::Vec2 {
    let nx = grid.nx;
    let f = &grid.water.flux;
    let east = f[c][0] - if i + 1 < nx { f[c + 1][1] } else { 0. };
    let west = if i > 0 { f[c - 1][0] } else { 0. } - f[c][1];
    let south = f[c][2] - if k + 1 < grid.nz { f[c + nx][3] } else { 0. };
    let north = if k > 0 { f[c - nx][2] } else { 0. } - f[c][3];
    face_velocity(grid, c, [east, -west, south, -north])
}

#[inline]
fn face_velocity(grid: &Grid, c: usize, q: [f32; 4]) -> glam::Vec2 {
    let section = grid.water.depth[c].max(WET) * grid.cell;
    glam::Vec2::new(q[0] - q[1], q[2] - q[3]) * 0.5 / section
}

/// Carries sediment with the water, then trades it with the ground: a flow
/// under its capacity wears the top away, one over it drops the excess, and
/// water drying out drops all it carries.
fn erode(
    grid: &mut Grid,
    e: &Erosion,
    materials: &[super::Material],
    ranges: &[(usize, usize, usize, usize)],
    dt: f32,
) {
    let (nx, nz) = (grid.nx, grid.nz);
    let area = grid.cell * grid.cell;
    let mut touched = Vec::new();
    // One suspended material per cell. At a confluence deposit the smaller
    // incompatible load at its destination instead of changing its identity.
    let mut deposits = Vec::new();
    let mut combine = |c: usize, amount: &mut f32, kind: &mut u8, incoming: f32, material: u8| {
        if *amount == 0. || *kind == material {
            *kind = material;
            *amount += incoming;
        } else if incoming > *amount {
            deposits.push((c, *kind, *amount));
            *kind = material;
            *amount = incoming;
        } else {
            deposits.push((c, material, incoming));
        }
    };
    // Carry: what leaves a column goes where its water goes (upwind).
    for &(x0, x1, z0, z1) in ranges {
        for k in z0..z1 {
            for i in x0..x1 {
                let c = k * nx + i;
                let w = &grid.water;
                let s = w.sediment[c];
                let d = w.depth[c];
                if s <= 0. || d <= WET {
                    continue;
                }
                let f = w.flux[c];
                let total = f[0] + f[1] + f[2] + f[3];
                if total <= 0. {
                    continue;
                }
                let leaving = s * (total * dt / (d * area)).min(1.);
                let material = w.sediment_material[c];
                let around = [
                    (i + 1 < nx).then(|| c + 1),
                    (i > 0).then(|| c - 1),
                    (k + 1 < nz).then(|| c + nx),
                    (k > 0).then(|| c - nx),
                ];
                let w = &mut grid.water;
                w.sediment[c] -= leaving;
                for (face, n) in around.into_iter().enumerate() {
                    // Through an open edge it leaves the site with the water.
                    let Some(n) = n else { continue };
                    let share = leaving * f[face] / total;
                    if share <= 0. {
                        continue;
                    }
                    if w.carry[n] == 0. {
                        touched.push(n);
                    }
                    combine(
                        n,
                        &mut w.carry[n],
                        &mut w.carry_material[n],
                        share,
                        material,
                    );
                }
            }
        }
    }
    let w = &mut grid.water;
    for &n in &touched {
        combine(
            n,
            &mut w.sediment[n],
            &mut w.sediment_material[n],
            w.carry[n],
            w.carry_material[n],
        );
        w.carry[n] = 0.;
    }
    // Trade with the ground.
    let mut out = [0f32; super::MAX_MATERIALS];
    let (mut eroded, mut deposited) = (0f64, 0f64);
    for &(x0, x1, z0, z1) in ranges {
        for k in z0..z1 {
            for i in x0..x1 {
                let c = k * nx + i;
                let d = grid.water.depth[c];
                let s = grid.water.sediment[c];
                if d <= WET && s <= 0. {
                    continue;
                }
                let capacity = if d > WET {
                    e.capacity * velocity(grid, c).length() * d.min(1.)
                } else {
                    0.
                };
                let change = if s < capacity {
                    let want = (e.pickup_rate * (capacity - s) * dt).min(e.max_rate_m_s * dt);
                    let column = &mut grid.columns[c];
                    let Some(top) = column.layers().last().copied() else {
                        continue;
                    };
                    // Do not relabel another material at the bottom of a thin stratum.
                    if s > 0. && grid.water.sediment_material[c] != top.material {
                        continue;
                    }
                    out.fill(0.);
                    let got = column.cut_up_to(
                        column.height - want,
                        e.strength,
                        materials,
                        &mut out,
                        top.thickness,
                    );
                    if got > 0. {
                        grid.water.sediment_material[c] = top.material;
                        grid.water.sediment[c] += got;
                        eroded += f64::from(got);
                    }
                    got
                } else {
                    let drop = if d <= WET {
                        s
                    } else {
                        (e.settle_rate * (s - capacity) * dt).min(s)
                    };
                    let m = grid.water.sediment_material[c];
                    grid.columns[c].add(m, drop);
                    grid.water.sediment[c] -= drop;
                    deposited += f64::from(drop);
                    drop
                };
                if change > 0. {
                    // The chunk now differs from the document (bake and
                    // checkpoints store it), before it is worth a remesh.
                    grid.changed[(k / CHUNK) * grid.chunks_x + i / CHUNK] = true;
                }
                let w = &mut grid.water;
                w.worn[c] += change;
                // Remesh, re-collide and settle once a column moved 5 mm.
                if w.worn[c] > 5e-3 {
                    w.worn[c] = 0.;
                    grid.touch(c);
                }
            }
        }
    }
    for (c, material, amount) in deposits {
        grid.columns[c].add(material, amount);
        deposited += f64::from(amount);
        grid.changed[(c / nx / CHUNK) * grid.chunks_x + c % nx / CHUNK] = true;
        grid.water.worn[c] += amount;
        if grid.water.worn[c] > 5e-3 {
            grid.water.worn[c] = 0.;
            grid.touch(c);
        }
    }
    let w = &mut grid.water;
    w.eroded_m3 += eroded * f64::from(area);
    w.deposited_m3 += deposited * f64::from(area);
}

/// Water of one grid for native checkpoints: every chunk holding water,
/// flux or sediment, exactly, and the chunk flags.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct FieldState {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    components: Vec<(String, String)>,
    /// "cx,cz" → depth, flux (4 per column), sediment, sediment material
    /// and wear, each base64.
    chunks: std::collections::BTreeMap<String, [String; 5]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    excluded: Option<String>,
    wet: Vec<u32>,
    changed: Vec<u32>,
    eroded_m3: f64,
    deposited_m3: f64,
}

pub fn state(grid: &Grid) -> FieldState {
    let w = &grid.water;
    if w.flux.is_empty() {
        return FieldState::default();
    }
    let mut chunks = std::collections::BTreeMap::new();
    for cz in 0..grid.chunks_z {
        for cx in 0..grid.chunks_x {
            let (x0, x1, z0, z1) = chunk_range([grid.nx as u32, grid.nz as u32], cx, cz);
            let cells: Vec<usize> = (z0..z1)
                .flat_map(|k| (x0..x1).map(move |i| k * grid.nx + i))
                .collect();
            let used = cells.iter().any(|&c| {
                w.depth[c] != 0.
                    || w.flux[c].iter().any(|f| *f != 0.)
                    || w.sediment.get(c).is_some_and(|s| *s != 0.)
                    || w.worn.get(c).is_some_and(|s| *s != 0.)
            });
            if !used {
                continue;
            }
            let at = |v: &Vec<f32>, c: usize| v.get(c).copied().unwrap_or(0.);
            chunks.insert(
                format!("{cx},{cz}"),
                [
                    super::pack(cells.iter().map(|&c| w.depth[c])),
                    super::pack(cells.iter().flat_map(|&c| w.flux[c])),
                    super::pack(cells.iter().map(|&c| at(&w.sediment, c))),
                    super::pack(
                        cells
                            .iter()
                            .map(|&c| f32::from(w.sediment_material.get(c).copied().unwrap_or(0))),
                    ),
                    super::pack(cells.iter().map(|&c| at(&w.worn, c))),
                ],
            );
        }
    }
    let flags = |v: &[bool]| {
        v.iter()
            .enumerate()
            .filter(|(_, s)| **s)
            .map(|(i, _)| i as u32)
            .collect()
    };
    FieldState {
        components: w
            .ids
            .iter()
            .cloned()
            .zip(w.parts.iter().map(|v| super::pack(v.iter().copied())))
            .collect(),
        chunks,
        excluded: (!w.excluded.is_empty()).then(|| super::pack(w.excluded.iter().copied())),
        wet: flags(&w.wet),
        changed: flags(&w.changed),
        eroded_m3: w.eroded_m3,
        deposited_m3: w.deposited_m3,
    }
}

pub fn restore(grid: &mut Grid, state: FieldState, materials: usize) -> Result<()> {
    let chunks = grid.chunks_x * grid.chunks_z;
    if state
        .wet
        .iter()
        .chain(&state.changed)
        .any(|c| *c as usize >= chunks)
    {
        return Err(invalid(
            "Earthwork water checkpoint indices are out of range",
        ));
    }
    let (nx, nz, chunks_x, chunks_z) = (grid.nx, grid.nz, grid.chunks_x, grid.chunks_z);
    let n = nx * nz;
    let w = &mut grid.water;
    if w.flux.is_empty() {
        return if state == FieldState::default() {
            Ok(())
        } else {
            Err(invalid("Unexpected hydraulic state for inactive water"))
        };
    }
    if state.excluded.is_some() == w.excluded.is_empty() {
        return Err(invalid("Incompatible water displacement checkpoint"));
    }
    if let Some(encoded) = &state.excluded {
        w.excluded = super::unpack(encoded, n)?;
        if w.excluded.iter().any(|v| !(0. ..=20.).contains(v)) {
            return Err(invalid("Invalid excluded water height"));
        }
    }
    w.balance = None;
    w.depth = vec![0.; n];
    w.flux = vec![[0.; 4]; n];
    w.sediment.fill(0.);
    w.sediment_material.fill(0);
    w.worn.fill(0.);
    for (key, data) in &state.chunks {
        let (cx, cz) = super::parse_key(key)
            .filter(|(x, z)| *x < chunks_x && *z < chunks_z)
            .ok_or_else(|| invalid(format!("Earthwork water checkpoint: bad chunk `{key}`")))?;
        let (x0, x1, z0, z1) = chunk_range([nx as u32, nz as u32], cx, cz);
        let cells: Vec<usize> = (z0..z1)
            .flat_map(|k| (x0..x1).map(move |i| k * nx + i))
            .collect();
        let m = cells.len();
        let depth = super::unpack(&data[0], m)?;
        let flux = super::unpack(&data[1], m * 4)?;
        let sediment = super::unpack(&data[2], m)?;
        let material = super::unpack(&data[3], m)?;
        let worn = super::unpack(&data[4], m)?;
        if depth.iter().chain(&sediment).any(|v| *v < 0.)
            || material
                .iter()
                .any(|v| v.fract() != 0. || !(0. ..materials as f32).contains(v))
        {
            return Err(invalid(
                "Earthwork water checkpoint values are out of range",
            ));
        }
        for (j, &c) in cells.iter().enumerate() {
            w.depth[c] = depth[j];
            w.flux[c] = [
                flux[4 * j],
                flux[4 * j + 1],
                flux[4 * j + 2],
                flux[4 * j + 3],
            ];
            if !w.sediment.is_empty() {
                w.sediment[c] = sediment[j];
                w.sediment_material[c] = material[j] as u8;
                w.worn[c] = worn[j];
            } else if sediment[j] != 0. || worn[j] != 0. {
                return Err(invalid("Sediment requires erosion"));
            }
        }
    }
    if !state.components.iter().map(|(id, _)| id).eq(w.ids.iter()) {
        return Err(invalid("Water component identities changed"));
    }
    if !w.ids.is_empty() {
        w.load_liquids(
            &state
                .components
                .iter()
                .map(|(_, s)| Some(s.as_str()))
                .collect::<Vec<_>>(),
        )?;
    }
    w.wet.fill(false);
    w.changed.fill(false);
    for c in state.wet {
        w.wet[c as usize] = true;
    }
    for c in state.changed {
        w.changed[c as usize] = true;
    }
    // Meshes are drawn state: rebuild every wet chunk's.
    w.meshed = vec![0.; n];
    w.meshed_flow.clear();
    w.stale.fill(false);
    for (c, wet) in w.wet.iter().enumerate() {
        w.stale[c] = *wet;
    }
    w.eroded_m3 = state.eroded_m3;
    w.deposited_m3 = state.deposited_m3;
    Ok(())
}

/// Drops all carried material where it is.
pub fn drop_sediment(grid: &mut Grid) {
    for c in 0..grid.water.sediment.len() {
        let s = grid.water.sediment[c];
        if s > 0. {
            let m = grid.water.sediment_material[c];
            grid.columns[c].add(m, s);
            grid.water.sediment[c] = 0.;
            grid.water.worn[c] = 0.;
            grid.touch(c);
        }
    }
}

/// Volume carried by the water, m³.
pub fn suspended(grid: &Grid) -> f64 {
    let area = f64::from(grid.cell * grid.cell);
    grid.water
        .sediment
        .iter()
        .map(|s| f64::from(*s))
        .sum::<f64>()
        * area
}

/// Snapshot the depths and velocities used to draw this chunk.
pub fn mark_meshed(grid: &mut Grid, cx: usize, cz: usize) {
    grid.water.meshed_flow.resize(grid.water.depth.len(), glam::Vec2::ZERO);
    let (x0, x1, z0, z1) = chunk_range([grid.nx as u32, grid.nz as u32], cx, cz);
    for k in z0..z1 {
        for i in x0..x1 {
            let c = k * grid.nx + i;
            grid.water.meshed_flow[c] = if grid.water.depth[c] > WET && !grid.water.flux.is_empty() {
                column_velocity(grid, c, i, k).clamp_length_max(5.)
            } else { glam::Vec2::ZERO };
            grid.water.meshed[c] = grid.water.depth[c] + grid.water.exclusion(c);
        }
    }
    grid.water.stale[cz * grid.chunks_x + cx] = false;
}

// The vertex at k touches columns k-1 and k. Keep the upper bound exclusive
// so the first and last vertices each include their one incident column.
fn incident_columns(k: usize, count: usize) -> std::ops::Range<usize> {
    k.saturating_sub(1)..(k + 1).min(count)
}

// Use the same wet neighbours and face slopes for authored water
// and the read-only planetary detail views.
fn surface_corner(
    [a, b]: [usize; 2],
    [nx, nz]: [usize; 2],
    cell: f32,
    threshold: f32,
    at: impl Fn(usize) -> (f32, f32),
    flow: impl Fn(usize) -> glam::Vec2,
) -> (f32, glam::Vec3, f32, bool, glam::Vec3) {
    let mut mean = glam::Vec2::ZERO;
    let mut energy = 0.;
    let mut sum = 0.;
    let mut count = 0.;
    let mut corner_depth = 0.;
    let (mut low, mut high) = (f32::INFINITY, f32::NEG_INFINITY);
    let (mut dx, mut dz) = (0., 0.);
    let (mut pairs_x, mut pairs_z) = (0., 0.);
    for k in incident_columns(b, nz) {
        for i in incident_columns(a, nx) {
            let c = k * nx + i;
            if at(c).1 <= threshold {
                continue;
            }
            let y = at(c).0;
            low = low.min(y);
            high = high.max(y);
            sum += y;
            corner_depth += at(c).1;
            let v = flow(c).clamp_length_max(5.);
            mean += v;
            energy += v.length_squared();
            count += 1.;
            if i == a && i > 0 && at(c - 1).1 > threshold {
                dx += y - at(c - 1).0;
                pairs_x += 1.;
            }
            if k == b && k > 0 && at(c - nx).1 > threshold {
                dz += y - at(c - nx).0;
                pairs_z += 1.;
            }
        }
    }
    // RMS velocity contrast across wet columns. Uniform translation
    // gives no mixing, and a dry bank cannot create a false shear layer.
    mean /= f32::max(1., count);
    let shear = (energy / f32::max(1., count) - mean.length_squared()).max(0.).sqrt();
    let y = sum / f32::max(1., count);
    let normal = glam::Vec3::new(
        -dx / f32::max(1., pairs_x),
        cell,
        -dz / f32::max(1., pairs_z),
    )
    .normalize_or(glam::Vec3::Y);

    (
        y,
        normal,
        corner_depth / f32::max(1., count),
        (high - y).max(y - low) > cell * 0.5,
        glam::Vec3::new(mean.x, shear / (0.6 + shear), mean.y),
    )
}

/// Triangles of the water surface over one chunk: one quad per wet column,
/// corners at the mean surface of the wet columns around them.
pub fn chunk_vertices(
    grid: &Grid,
    cx: usize,
    cz: usize,
    params: &Water,
) -> Vec<crate::render::Vertex> {
    let threshold = WET;
    let (x0, x1, z0, z1) = chunk_range([grid.nx as u32, grid.nz as u32], cx, cz);
    let (nx, nz) = (grid.nx, grid.nz);
    let w = &grid.water;
    let surface = |c: usize| grid.column_top(c) + w.depth[c] + w.exclusion(c);
    // Share height and shading normal at every wet corner, including
    // corners on a chunk boundary. Only differences across wet faces
    // contribute slope. A dry neighbour is not a drop to the ground.
    let stride = x1 - x0 + 1;
    let mut corners = Vec::with_capacity(stride * (z1 - z0 + 1));
    for b in z0..=z1 {
        for a in x0..=x1 {
            let (y, normal, depth, _, motion) = surface_corner([a, b], [nx, nz], grid.cell, threshold, |c| {
                (surface(c), w.depth[c])
            }, |c| if w.flux.is_empty() { glam::Vec2::ZERO } else { velocity(grid, c) });
            let position = [
                grid.origin.x + a as f32 * grid.cell,
                y,
                grid.origin.z + b as f32 * grid.cell,
            ];
            corners.push((position, normal.to_array(), depth, motion));
        }
    }
    let mut out = Vec::new();
    let shallow = glam::Vec3::from(params.shallow_color);
    let deep = glam::Vec3::from(params.deep_color);
    for k in z0..z1 {
        for i in x0..x1 {
            let c = k * nx + i;
            let d = w.depth[c];
            if d <= threshold {
                continue;
            }
            let first = (k - z0) * stride + i - x0;
            let quad = [first, first + 1, first + stride + 1, first + stride];
            let absorb = 1. - (-d / params.clarity_m).exp();
            let colour = shallow.lerp(deep, absorb);
            let coverage = params.opacity + (1. - params.opacity) * absorb;
            let (colour, coverage) = if w.parts.is_empty() {
                (colour, coverage)
            } else {
                w.tint(c, params, colour, coverage)
            };
            for t in [0, 2, 1, 0, 3, 2] {
                let (position, normal, depth, motion) = corners[quad[t]];
                let mut v = super::vertex(position, normal, colour.to_array());
                v.rest_position = motion.to_array();
                v.material_projection_weights = [coverage, depth, 0.];
                out.push(v);
            }
        }
    }
    out
}

/// Water at a point: surface and ground height (world Y) and the flow
/// velocity of the column, when the column is wet.
pub fn at(grid: &Grid, p: glam::Vec3) -> Option<(f32, f32, glam::Vec3)> {
    if grid.water.flux.is_empty() || !grid.contains(p) {
        return None;
    }
    let i = (((p.x - grid.origin.x) / grid.cell) as usize).min(grid.nx - 1);
    let k = (((p.z - grid.origin.z) / grid.cell) as usize).min(grid.nz - 1);
    let c = grid.index(i, k);
    let w = &grid.water;
    let d = w.depth[c];
    if d <= WET {
        return None;
    }
    let ground = grid.column_top(c);
    let v = column_velocity(grid, c, i, k);
    let flow = glam::Vec3::new(v.x, 0., v.y);
    Some((ground + d + w.exclusion(c), ground, flow))
}

/// Total water over a grid, m³.
pub fn volume(grid: &Grid) -> f64 {
    let area = f64::from(grid.cell * grid.cell);
    grid.water.depth.iter().map(|d| f64::from(*d)).sum::<f64>() * area
}

pub fn encode(grid: &Grid, cx: usize, cz: usize) -> Option<String> {
    if grid.water.flux.is_empty() {
        return None;
    }
    let (x0, x1, z0, z1) = chunk_range([grid.nx as u32, grid.nz as u32], cx, cz);
    let mut bytes = Vec::with_capacity((x1 - x0) * (z1 - z0) * 4);
    let mut any = false;
    for k in z0..z1 {
        for i in x0..x1 {
            let d = grid.water.depth[k * grid.nx + i];
            any |= d > 0.;
            bytes.extend_from_slice(&d.to_le_bytes());
        }
    }
    any.then(|| base64::engine::general_purpose::STANDARD.encode(bytes))
}

pub fn decode(site: &Site, cx: usize, cz: usize, data: &str) -> Result<Vec<f32>> {
    let bad = || {
        invalid(format!(
            "Site `{}`: water chunk {cx},{cz} is corrupt",
            site.id
        ))
    };
    let (cxn, czn) = super::chunk_counts(site.cells);
    if cx >= cxn || cz >= czn {
        return Err(bad());
    }
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(data)
        .map_err(|_| bad())?;
    let (x0, x1, z0, z1) = chunk_range(site.cells, cx, cz);
    if bytes.len() != (x1 - x0) * (z1 - z0) * 4 {
        return Err(bad());
    }
    bytes
        .chunks_exact(4)
        .map(|b| {
            let d = f32::from_le_bytes(b.try_into().unwrap());
            (d.is_finite() && (0. ..=1000.).contains(&d))
                .then_some(d)
                .ok_or_else(bad)
        })
        .collect()
}
