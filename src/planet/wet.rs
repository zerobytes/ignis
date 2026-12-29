//! The planet's rolling surface sample. Only this adapter deals with anchors,
//! terrain support and canopy placements. No world-sized grids or GPU readback.
use super::{grass, residency::Anchor, runtime::World};
use crate::weather::{
    Control,
    deposit::{self, Column},
    surface::{Contact, Film, Receiver, Surfaces},
};
use crate::{earthwork::water, weather::surface::PuddleModel};
use bytemuck::{Pod, Zeroable};
use glam::{DVec3, Vec2, Vec3};
use serde::Serialize;
mod flow;
pub(crate) mod tracks;

const SIDE: usize = water::regional::SIDE;
const N: usize = SIDE * SIDE;
const SPACING: f32 = 0.75;
const HALF: f32 = SIDE as f32 * SPACING * 0.5;
// Diffuse light varies more slowly than water on the ground. The wider
// footprint shares the surface patch centre and its 3 m lattice shifts.
const SKY_SPACING: f32 = SPACING * 2.;
const SKY_HALF: f32 = SIDE as f32 * SKY_SPACING * 0.5;
type SkyCover = [[u32; 4]; N / 16];

#[derive(Clone, Copy)]
struct Site {
    height: f32,
    exposure: f32,
    crown: f32,
    retention: f32,
    grass: f32,
    film: Film,
    snow: Column,
    rim: super::hydrography::Rim,
    clearance: f32,
    swash: Option<f32>,
}
impl Default for Site {
    fn default() -> Self {
        Self {
            height: f32::NAN,
            exposure: 1.,
            crown: f32::NEG_INFINITY,
            retention: 0.,
            grass: 0.,
            film: Default::default(),
            snow: Default::default(),
            rim: Default::default(),
            clearance: 0.,
            swash: None,
        }
    }
}
impl Site {
    // The column stores SWE over the entire cell. Spread its retained
    // volume over the crown footprint only. Interception stays in the load.
    fn crown_depth(&self, density: f64) -> f64 {
        let area = 1. - self.exposure;
        if area > 0. {
            deposit::depth(self.snow.canopy / f64::from(area), density)
        } else {
            0.
        }
    }
}
#[derive(Clone, Serialize)]
pub struct Reading {
    pub puddle_model: PuddleModel,
    pub hydraulics: Option<Hydraulics>,
    pub soil: f32,
    pub bark: f32,
    pub leaf: f32,
    pub grass: f32,
    pub stone: f32,
    pub exposure: f32,
    pub puddle_mm: f32,
    pub puddle_cells: usize,
    pub runup_cells: usize,
    pub runup_elevation_m: f32,
    pub deepest: Option<[f32; 3]>,
    pub rain_mm_h: f32,
    pub snow_swe_mm: f64,
    pub canopy_swe_mm: f64,
    pub canopy_snow_depth_m: f64,
    pub snow_depth_m: f64,
    /// Manual exposure only, excluding scene pre-roll and elapsed gameplay.
    pub added_precipitation_s: f64,
    pub snow_balance: SnowBalance,
}
/// Litres of water equivalent in valid cells over the last surface step.
/// Recentring happens before the opening inventory is sampled.
#[derive(Clone, Copy, Default, Serialize)]
pub struct SnowBalance {
    pub initial_l: f64,
    pub snowfall_l: f64,
    pub ground_l: f64,
    pub canopy_l: f64,
    pub melt_l: f64,
    pub residual_l: f64,
}
#[derive(Clone, Serialize)]
pub struct Hydraulics {
    pub soil_mm: f64,
    pub soil_saturation: f64,
    pub intercepted_mm: f64,
    pub cell_m: f32,
    pub volume_l: f64,
    pub displaced_l: f64,
    pub velocity_m_s: [f32; 3],
    pub balance: serde_json::Value,
    pub waves: serde_json::Value,
}
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub(crate) struct Gpu {
    pub profiles: [[f32; 4]; 5],
    pub axis_x: [f32; 4],
    pub axis_z: [f32; 4],
    pub water: [f32; 4],
    pub origin: [f32; 4],
    pub cells: [[u32; 4]; N / 4],
    pub snow_color: [f32; 4],
    pub snow_cells: [[u32; 4]; N / 16],
    pub crown: [f32; 4],
    pub sky_cover: SkyCover,
    pub levels: [[f32; 4]; flow::LEVELS],
    pub runoff: [[[u32; 4]; N / 4]; flow::LEVELS],
    pub wave_map: [f32; 4],
    pub wave_light: [f32; 4],
    pub wave_body: [f32; 4],
    pub snow_tracks: [[f32; 4]; tracks::COUNT],
    pub water_color: [f32; 4],
    pub water_lens: [f32; 4],
    pub basin: [f32; 4],
    pub swell: [[f32; 4]; 8],
    pub hull: [[f32; 4]; 3],
    pub shore: [f32; 4],
    pub shore_cells: [[u32; 4]; 1024],
}

impl Gpu {
    fn optics(&mut self, s: &Surfaces) {
        self.wave_light[2] = s.waves.wind;
        self.wave_light[3] = s.waves.caustics;
        let optics = s.water_optics;
        self.water_color = Vec3::from(optics.color).extend(optics.clarity_m).to_array();
        self.water_lens = [
            optics.refraction,
            optics.reflection_steps as f32,
            optics.shore_depth_m,
            optics.mixing_strength,
        ];
    }

    // A permanent reach has optics even on a planet with no weather event.
    pub(super) fn perennial(tick: u64, s: &Surfaces) -> Self {
        let mut gpu = Self::zeroed();
        gpu.axis_x = Vec3::X.extend(0.).to_array();
        gpu.axis_z = Vec3::Z.extend(0.).to_array();
        gpu.water = [SPACING, (tick % 36000) as f32 / 60., 0., 0.];
        gpu.runoff.fill([[0x00808000; 4]; N / 4]);
        for level in &mut gpu.levels {
            *level = [0., 0., 1., 0.];
        }
        gpu.optics(s);
        gpu
    }
}

/// Snow thickness for generated vegetation. Keep the physical depth separate
/// from the saturating colour mask in the scene uniform.
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub(crate) struct SnowField {
    pub axis_x: [f32; 4],
    pub axis_z: [f32; 4],
    // Open depth, minimum depth, spacing and side length in samples.
    pub metric: [f32; 4],
    pub depth: [[f32; 4]; N / 4],
}

/// The film atlas compresses depth for shading and saturates in deep pools.
/// Keep millimetres alongside its two signed velocity bytes for vegetation.
pub(crate) type GrassWater = [[[u32; 4]; N / 4]; flow::LEVELS];

pub(super) enum Exposure {
    Batch,
    Preview(f32),
    Accumulate(f32),
}

pub(super) struct Patch {
    tracks: tracks::Tracks,
    pub(super) anchor: Anchor,
    origin: Vec2,
    sky_cover: SkyCover,
    cells: Vec<Site>,
    open: Film,
    // Reference column for a full crown. Its total is also the open-air
    // equivalent because both layers share a single thaw budget.
    reference: Column,
    added_precipitation_s: f64,
    balance: SnowBalance,
    rate: f32,
    flow: Option<flow::Flow>,
}
fn terrain_patch(world: &World, anchor: Anchor, origin: Vec2, side: usize) -> (Vec<f32>, Vec<f32>) {
    raster_bed(world, anchor, origin, side, SPACING)
}

pub(super) fn raster_bed(world: &World, anchor: Anchor, origin: Vec2, side: usize, spacing: f32) -> (Vec<f32>, Vec<f32>) {
    let mut heights = vec![f32::NAN; side * side];
    let mut slopes = vec![0.; side * side];
    let q = world.anchor.rotation_to(anchor);
    let offset = world.anchor.origin_in(anchor);
    let c = offset.as_vec3();
    let half = spacing * (side as f32 * 0.5);
    let radius = (origin + Vec2::splat(half) - Vec2::new(c.x, c.z))
        .abs()
        .max_element()
        + half
        + 2.;
    let bounds = Vec3::new(radius, 80., radius);
    for surface in &world.surfaces {
        if let Some(triangles) = surface.triangles(-bounds, bounds) {
            for tri in triangles {
                let p = tri.map(|xyz| q * Vec3::from(xyz).as_dvec3() + offset);
                grass::raster_triangle(
                    p,
                    origin.to_array(),
                    spacing,
                    side,
                    &mut heights,
                    &mut slopes,
                    Vec3::Y,
                );
            }
        }
    }
    (heights, slopes)
}

impl Patch {
    /// Planet rendering follows the actor. Lock the directional raster to
    /// the stationary patch on the two light-plane axes, leaving depth and
    /// the authored light volume unchanged to within half a texel per axis.
    pub(super) fn align_shadow(&self, current: Anchor, light: &mut crate::model::Light) {
        let Some(shadow) = &mut light.shadow else {
            return;
        };
        let direction = DVec3::from(light.direction.map(f64::from)).normalize();
        // Match render::shadow_view_projection's look-at basis.
        let up = if direction.y.abs() > 0.95 {
            DVec3::Z
        } else {
            DVec3::Y
        };
        let right = direction.cross(up).normalize();
        let texel = 2. * f64::from(shadow.extent) / f64::from(shadow.resolution);
        let mut center = DVec3::from(shadow.center.map(f64::from));
        let origin = self.anchor.origin_in(current);
        for axis in [right, right.cross(direction)] {
            let phase = (center - origin).dot(axis) / texel;
            center += axis * ((phase.round() - phase) * texel);
        }
        shadow.center = center.as_vec3().to_array();
    }

    pub fn new(anchor: Anchor) -> Self {
        Self {
            anchor,
            origin: Vec2::ZERO,
            sky_cover: [[0; 4]; N / 16],
            cells: Vec::new(),
            open: Default::default(),
            tracks: Default::default(),
            reference: Default::default(),
            added_precipitation_s: 0.,
            balance: Default::default(),
            rate: 0.,
            flow: None,
        }
    }
    fn rebuild(&mut self, world: &World, centre: Vec2) {
        let snap = SPACING * 4.;
        let origin = (centre / snap).round() * snap - Vec2::splat(HALF);
        let (heights, slopes) = terrain_patch(world, self.anchor, origin, SIDE);
        let mut cells = vec![Site::default(); N];
        let shift = ((origin - self.origin) / SPACING).round().as_ivec2();
        let canopy = self.canopies(world, origin);
        // Integrate projected crowns on the stationary world lattice only
        // when the patch moves. Wind can move individual sun shadows without
        // copying their silhouettes into the diffuse sky illumination.
        let sky_origin = origin + Vec2::splat(HALF - SKY_HALF);
        self.sky_cover = [[0; 4]; N / 16];
        for i in 0..N {
            let cell = Vec2::new((i % SIDE) as f32, (i / SIDE) as f32);
            let p = sky_origin + (cell + Vec2::splat(0.5)) * SKY_SPACING;
            let mut open = 1.;
            for &(center, radius, _, blocking) in &canopy {
                let spread = radius * radius + SKY_SPACING * SKY_SPACING;
                let weight = (1. - p.distance_squared(center) / spread).max(0.);
                open *= 1. - blocking * weight * (radius * radius / spread);
            }
            let cover = ((1. - open).clamp(0., 1.) * 255.).round() as u32;
            self.sky_cover[i / 16][i / 4 % 4] |= cover << (8 * (i % 4));
        }
        for (i, site) in cells.iter_mut().enumerate() {
            let (x, z) = (i % SIDE, i / SIDE);
            let y = heights[i];
            if !y.is_finite() {
                continue;
            }
            site.height = y;
            let pos = origin + (Vec2::new(x as f32, z as f32) + Vec2::splat(0.5)) * SPACING;
            let local = DVec3::new(pos.x as f64, y as f64, pos.y as f64);
            if let Some(map) = &world.sampler.hydro {
                let (unit, bed) = self.anchor.unproject(local);
                let (_, clearance, _, rim) = map.column(unit, bed);
                site.rim = rim;
                site.clearance = clearance as f32;
            }
            if let Some(g) = &world.grass {
                let (unit, h) = self.anchor.unproject(local);
                let p = self.anchor.point_in(g.anchor, local);
                let cover = g
                    .config
                    .coverage(p.x.hypot(p.z) as f32, h as f32, slopes[i]);
                site.grass = g.config.blade_height_meters[0]
                    * cover
                    * world
                        .environment
                        .as_ref()
                        .map_or(1., |env| env.grass_coverage(unit, world.sampler.hydro.as_ref().is_some_and(|m| m.riparian(unit))));
            }
            for &(center, radius, top, blocking) in &canopy {
                let r2 = (pos - center).length_squared() / (radius * radius);
                if r2 < 1. && top > y {
                    site.exposure *= 1. - blocking * (1. - r2).sqrt();
                    site.crown = site.crown.max(top);
                }
            }
            // Water stays in depressions and surface texture on nearly level
            // ground. A steep face drains even when its material is saturated.
            let mut hollow = 0.;
            if x > 0 && x + 1 < SIDE && z > 0 && z + 1 < SIDE {
                for k in [i - 1, i + 1, i - SIDE, i + SIDE] {
                    if heights[k].is_finite() {
                        hollow += (heights[k] - y) * 0.25;
                    }
                }
            }
            let level = ((slopes[i] - 0.978) / 0.022).clamp(0., 1.);
            site.retention = (level * (0.63 + hollow * 8.)).clamp(0., 1.);
            let a = x as i32 + shift.x;
            let b = z as i32 + shift.y;
            if (0..SIDE as i32).contains(&a)
                && (0..SIDE as i32).contains(&b)
                && let Some(old) = self
                    .cells
                    .get(b as usize * SIDE + a as usize)
                    .filter(|c| c.height.is_finite())
            {
                site.film = old.film;
                site.snow = old.snow;
            } else {
                site.film = self.open;
                site.snow.canopy = self.reference.canopy * f64::from(1. - site.exposure);
                site.snow.ground = self.reference.total() - site.snow.canopy;
                site.film.pool_mm *= site.retention * site.exposure;
                for k in [0, 1, 3, 4] {
                    site.film.amounts[k] *= site.exposure;
                }
            }
        }
        self.origin = origin;
        self.cells = cells;
        if let Some(flow) = &mut self.flow {
            flow.rebuild(world, self.anchor, origin, &self.cells);
        }
    }
    pub(super) fn select(&mut self, s: &Surfaces) {
        if !s.enabled {
            return;
        }
        if !s.puddles {
            self.flow = None;
            self.open.pool_mm = 0.;
            for site in &mut self.cells {
                site.film.pool_mm = 0.;
            }
        } else if s.puddle_model == PuddleModel::Earthwork {
            if self.flow.is_none() && !self.cells.is_empty() {
                self.flow = Some(flow::Flow::new());
            }
            if let Some(f) = &mut self.flow {
                f.waves.configure(s.waves);
            }
        } else if let Some(flow) = self.flow.take() {
            // Never turn equilibrium storage into mobile rain when switching models.
            for (i, site) in self.cells.iter_mut().enumerate() {
                let uv = Vec2::new((i % SIDE) as f32, (i / SIDE) as f32);
                let p = self.origin + (uv + Vec2::splat(0.5)) * SPACING;
                if let Some((level, j)) = flow.sample(p) {
                    site.film.pool_mm = level.grid.water.depth[j] * 1000.;
                }
            }
        }
    }
    fn canopies(&self, world: &World, origin: Vec2) -> Vec<(Vec2, f32, f32, f32)> {
        let mut result = Vec::new();
        let centre = origin + Vec2::splat(HALF);
        for instance in world
            .meshes
            .instances
            .iter()
            .skip(world.terrain_material_count())
        {
            let base = Vec3::from(instance.position);
            if base.x.abs().max(base.z.abs()) > 64. {
                continue;
            }
            let Ok(asset) = world.meshes.asset(&instance.asset) else {
                continue;
            };
            if asset.material.rain_receiver() != crate::materials::wet::Receiver::Leaf {
                continue;
            }
            let Some(crown) = asset.material.foliage_shade else {
                continue;
            };
            let c = base
                + glam::Quat::from_array(instance.rotation)
                    * Vec3::from(crown.center)
                    * instance.scale;
            let p = world.anchor.point_in(self.anchor, c.as_dvec3()).as_vec3();
            let r = crown.radii[0].max(crown.radii[2]) * instance.scale;
            let pos = Vec2::new(p.x, p.z);
            if r > 0. && (pos - centre).abs().max_element() < SKY_HALF + r + SKY_SPACING {
                result.push((
                    pos,
                    r,
                    p.y + crown.radii[1] * instance.scale,
                    1. - crown.core,
                ));
            }
        }
        result
    }
    pub(super) fn step(
        &mut self,
        world: &World,
        control: Control,
        tick: u64,
        wind: f32,
        exposure: Exposure,
        body_radius: Option<f32>,
    ) {
        let e = control.event;
        let settings = &e.surfaces;
        let time = tick as f64 / 60.;
        // Manual intervals prescribe a dose at the current conditions. Normal
        // integration counts only the overlap with the scheduled event.
        let (seconds, active) = match exposure {
            Exposure::Batch => {
                let dt = crate::weather::BATCH_SECONDS;
                let prior =
                    if tick <= crate::weather::STRIDE && e.start_s == 0. && self.cells.is_empty() {
                        f64::from(settings.pre_rain_s)
                    } else {
                        0.
                    };
                (
                    dt + prior,
                    deposit::active_seconds(e.start_s, e.duration_s, time, dt) + prior,
                )
            }
            Exposure::Accumulate(t) => {
                self.added_precipitation_s += f64::from(t);
                (f64::from(t), f64::from(t))
            }
            Exposure::Preview(t) => (
                f64::from(t),
                if e.intensity_at(time) > 0. {
                    f64::from(t)
                } else {
                    0.
                },
            ),
        };
        let elapsed = seconds as f32;
        let current = world.anchor.origin_in(self.anchor);
        let mut centre = Vec2::new(current.x as f32, current.z as f32);
        if current.length() > 256. {
            if let Some(f) = &mut self.flow {
                f.shift(Vec2::new(current.x as f32, current.z as f32));
            }
            self.tracks = Default::default();
            self.anchor = world.anchor;
            self.cells.clear();
            centre = Vec2::ZERO;
        }
        if self.cells.is_empty()
            || (centre - self.origin - Vec2::splat(HALF))
                .abs()
                .max_element()
                > 3.
        {
            self.rebuild(world, centre);
        }
        let air = e.air(world.anchor.pose.altitude_meters);
        let rate = if control.enabled {
            e.intensity_at(time)
        } else {
            0.
        };
        let fraction = e.solid(air);
        self.rate = (rate * (1. - fraction)) as f32;
        let dose = if control.enabled {
            e.intensity_mm_h * active / 3_600_000.
        } else {
            0.
        };
        let solid = dose * fraction;
        let rain = ((dose - solid) * 1000.) as f32;
        let snow = settings.snow;
        let budget =
            deposit::melt_budget(air + snow.surface_offset_c, snow.melt_mm_h_per_c, seconds);
        let capacity = snow.canopy_capacity_mm * 0.001;
        let melt = self
            .reference
            .step(solid, budget, settings.interception.into(), capacity);
        self.tracks.bury(
            deposit::depth(solid, snow.density_kg_m3) as f32,
            deposit::depth(self.reference.total(), snow.density_kg_m3) as f32,
        );
        let drying_factor = (0.2 + 1.6 * (1. - e.humidity as f32))
            * (1. + 0.024 * wind.min(50.))
            * (1. + (air as f32 - 15.) * 0.022).clamp(0.2, 3.);
        let dry = elapsed * drying_factor;
        self.select(settings);
        let loss = (settings.evaporation_mm_h * drying_factor).min(1000.);
        self.open
            .step(settings, rain, (melt * 1000.) as f32, dry, 1., 1.);
        let mut released = [melt; N];
        let litres = f64::from(SPACING).powi(2) * 1000.;
        let mut balance = SnowBalance::default();
        let frame = world.swell.as_ref().map(|s| (s, s.frame(self.anchor)));
        let profiles = settings.profiles.entries();
        for (i, site) in self.cells.iter_mut().enumerate() {
            if site.height.is_finite() {
                let exposure = through(site, settings);
                balance.initial_l += site.snow.total() * litres;
                balance.snowfall_l += solid * litres;
                let melt = site
                    .snow
                    .step(solid, budget, f64::from(1. - exposure), capacity);
                balance.ground_l += site.snow.ground * litres;
                balance.canopy_l += site.snow.canopy * litres;
                balance.melt_l += melt * litres;
                released[i] = melt;
                site.swash = None;
                if site.rim.lake != 0 && site.clearance.abs() < 3. {
                    let cell = Vec2::new((i % SIDE) as f32, (i / SIDE) as f32);
                    let pos = self.origin + (cell + Vec2::splat(0.5)) * SPACING;
                    let mut depth = site.clearance;
                    if let Some((s, bands)) = &frame && s.lake == site.rim.lake {
                        depth += s.sample(bands, pos, site.clearance, site.rim.gain).0;
                        site.swash = Some(depth.max(0.));
                    }
                    let local = self.anchor.point_in(world.anchor,
                        DVec3::new(pos.x.into(), site.height.into(), pos.y.into()));
                    let xz = Vec2::new(local.x as f32, local.z as f32);
                    if let Some(boat) = &world.boat {
                        let wake = boat.displacement(xz);
                        if wake != 0. {
                            depth += wake;
                            site.swash = Some(depth.max(0.));
                        }
                    }
                    if let Some(shore) = world.shore.as_ref().and_then(|p| p.sample(world.anchor,xz,site.rim.lake)) {
                        let d = depth + (site.clearance + shore.eta - depth) * shore.weight;
                        site.swash = Some(d.max(0.));
                    }
                }
                site.film.step(
                    settings,
                    rain,
                    (melt * 1000.) as f32,
                    dry,
                    exposure,
                    site.retention,
                );
                // Retain only a surface film. Repeated overtopping refreshes
                // the film without injecting a lake's volume into rain runoff.
                if let Some(depth) = site.swash && depth > 0. {
                    for k in [0, 3, 4] {
                        let amount = (depth * 1000.).min(profiles[k].capacity_mm);
                        site.film.amounts[k] = site.film.amounts[k].max(amount);
                    }
                }
            }
        }
        balance.residual_l = balance.initial_l + balance.snowfall_l
            - balance.ground_l
            - balance.canopy_l
            - balance.melt_l;
        self.balance = balance;
        if let Some(flow) = &mut self.flow {
            if flow.levels.is_empty() {
                flow.rebuild(world, self.anchor, self.origin, &self.cells);
            }
            // Re-evaluate after a possible rebase above.
            let foot = body_radius.map(|radius| {
                (
                    world.anchor.origin_in(self.anchor).as_vec3()
                        + Vec3::Y * self.anchor.pose.altitude_meters as f32,
                    radius,
                )
            });
            flow.advance(
                &mut self.cells,
                centre,
                &released,
                melt,
                foot,
                flow::Shower::new(settings, dose - solid, seconds, loss),
            );
        }
    }
    pub(super) fn step_tracks(&mut self, current: Anchor, grounded: bool, s: &Surfaces) {
        if self.reference.total() == 0. {
            return;
        }
        let p = current.origin_in(self.anchor).as_vec3();
        let pos = Vec2::new(p.x, p.z);
        let depth = self.site(pos).map_or(0., |site| {
            deposit::depth(site.snow.ground, s.snow.density_kg_m3) as f32
        });
        self.tracks.step(pos, depth, grounded);
    }

    pub(super) fn track_samples(&self) -> Vec<std::sync::Arc<Vec<[u16; 4]>>> {
        self.tracks.samples()
    }

    // The moving contact is sampled on the physics clock. Rain and
    // regional transfers can stay on their slower weather clock.
    pub(super) fn step_waves(&mut self, current: Anchor, radius: Option<f32>, settings: &Surfaces) {
        let Some(flow) = &mut self.flow else { return };
        let Some(level) = flow.levels.first() else {
            return;
        };
        let body = radius.map(|r| {
            let p = current.origin_in(self.anchor).as_vec3()
                + Vec3::new(
                    flow.offset.x,
                    self.anchor.pose.altitude_meters as f32,
                    flow.offset.y,
                );
            (p, r)
        });
        flow.waves.step(level, body, settings.waves, 1. / 60.);
    }
    fn coord(&self, local: Vec2) -> Vec2 {
        (local - self.origin) / SPACING
    }
    fn site(&self, p: Vec2) -> Option<&Site> {
        let uv = self.coord(p);
        if uv.min_element() < 0. || uv.max_element() >= SIDE as f32 {
            return None;
        }
        self.cells
            .get(uv.y as usize * SIDE + uv.x as usize)
            .filter(|s| s.height.is_finite())
    }
    pub(super) fn inspect(&self, a: Anchor, point: [f32; 3], s: &Surfaces) -> Option<Reading> {
        let p = a
            .point_in(self.anchor, Vec3::from(point).as_dvec3())
            .as_vec3();
        let pos = Vec2::new(p.x, p.z);
        let regional = self.flow.as_ref().and_then(|f| f.sample(pos));
        let fallback = Site {
            film: self.open,
            snow: self.reference,
            ..Default::default()
        };
        let cell = self.site(pos).or(regional.map(|_| &fallback))?;
        let [soil, bark, leaf, grass, stone] = cell.film.levels(s);
        let threshold = if self.flow.is_some() {
            water::WET * 1000.
        } else {
            0.1
        };
        Some(Reading {
            puddle_model: s.puddle_model,
            hydraulics: regional.map(|(level, i)| {
                let flow = self.flow.as_ref().unwrap();
                let grid = &level.grid;
                let vel = level.velocity(i) + level.base_velocity[i];
                let stores = level.stores[i];
                Hydraulics {
                    soil_mm: stores.soil * 1000.,
                    soil_saturation: (stores.soil * 1000. / s.soil_storage.capacity_mm.max(0.001))
                        .min(1.),
                    intercepted_mm: stores.canopy * 1000.,
                    cell_m: grid.cell,
                    volume_l: flow.local_volume_l,
                    displaced_l: flow.levels[0].grid.water.displaced_volume(SPACING) * 1000.,
                    velocity_m_s: (self.anchor.rotation_to(a)
                        * DVec3::new(vel.x.into(), 0., vel.y.into()))
                    .as_vec3()
                    .to_array(),
                    balance: serde_json::json!(flow.totals),
                    waves: flow.waves.reading(pos + flow.offset),
                }
            }),
            soil,
            bark,
            leaf,
            grass,
            stone,
            exposure: through(cell, s),
            puddle_mm: regional.map_or(cell.film.pool_mm, |(level, i)| {
                level.depth(i) * 1000.
            }),
            runup_cells: self.cells.iter().filter(|c| c.clearance < 0. && c.swash.unwrap_or(0.) > 0.001).count(),
            runup_elevation_m: self.cells.iter().filter(|c| c.swash.unwrap_or(0.) > 0.001)
                .map(|c| -c.clearance).fold(0., f32::max),
            puddle_cells: self
                .cells
                .iter()
                .filter(|c| s.puddles && c.film.pool_mm > threshold)
                .count(),
            deepest: self
                .cells
                .iter()
                .enumerate()
                .filter(|(_, site)| s.puddles && site.film.pool_mm > threshold)
                .max_by(|(_, l), (_, r)| l.film.pool_mm.total_cmp(&r.film.pool_mm))
                .map(|(i, site)| {
                    let uv = self.origin
                        + SPACING
                            * (Vec2::new((i % SIDE) as f32, (i / SIDE) as f32) + Vec2::splat(0.5));
                    self.anchor
                        .point_in(a, Vec3::new(uv.x, site.height, uv.y).as_dvec3())
                        .as_vec3()
                        .to_array()
                }),
            rain_mm_h: self.rate,
            snow_swe_mm: cell.snow.ground * 1000.,
            canopy_swe_mm: cell.snow.canopy * 1000.,
            canopy_snow_depth_m: cell.crown_depth(s.snow.density_kg_m3),
            snow_depth_m: deposit::depth(cell.snow.ground, s.snow.density_kg_m3),
            added_precipitation_s: self.added_precipitation_s,
            snow_balance: self.balance,
        })
    }
    pub(super) fn grass_water(&self) -> Option<std::sync::Arc<GrassWater>> {
        let flow = self.flow.as_ref()?;
        (flow.totals.surface_m3 > 0.
            && flow
                .grass
                .iter()
                .flatten()
                .flatten()
                .any(|v| v & 65535 != 0))
        .then(|| std::sync::Arc::new(*flow.grass))
    }

    pub(super) fn snow_field(&self, current: Anchor, settings: &Surfaces) -> Option<SnowField> {
        let density = settings.snow.density_kg_m3;
        let open = deposit::depth(self.reference.total(), density) as f32;
        if open <= 0. {
            return None;
        }
        let q = self.anchor.rotation_to(current).as_quat();
        let p = current.origin_in(self.anchor).as_vec3();
        let mut field = SnowField {
            axis_x: (q * Vec3::X).extend(p.x - self.origin.x).to_array(),
            axis_z: (q * Vec3::Z).extend(p.z - self.origin.y).to_array(),
            metric: [open, open, SPACING, SIDE as f32],
            depth: [[open; 4]; N / 4],
        };
        for (i, site) in self.cells.iter().enumerate() {
            if site.height.is_finite() {
                let depth = deposit::depth(site.snow.ground, density) as f32;
                field.depth[i / 4][i % 4] = depth;
                field.metric[1] = field.metric[1].min(depth);
            }
        }
        Some(field)
    }
    // Only the excess layer is dynamic. Adding base_velocity here would
    // count the river or receiving jet twice.
    pub(super) fn rain_layer(&self, current: Anchor, point: Vec3) -> Option<(f32, Vec3)> {
        let flow = self.flow.as_ref()?;
        let p = current.point_in(self.anchor, point.as_dvec3()).as_vec3();
        let (level, i) = flow.sample(Vec2::new(p.x, p.z))?;
        let depth = level.grid.water.depth[i];
        if level.base_depth[i] <= water::WET || depth <= 0. {
            return None;
        }
        let v = level.velocity(i).clamp_length_max(5.) * (depth / 0.04).min(1.);
        let drift = self.anchor.rotation_to(current) * DVec3::new(v.x.into(), 0., v.y.into());
        Some((depth, drift.as_vec3()))
    }
    pub(super) fn draw_water(
        &self,
        current: Anchor,
        out: &mut Vec<crate::render_earthwork::Chunk>,
    ) {
        if let Some(flow) = &self.flow {
            flow.draw(self.anchor, current, out);
        }
    }
    pub(super) fn wave_samples(&self) -> Option<Vec<[u16; 4]>> {
        self.flow.as_ref()?.waves.samples()
    }

    pub(super) fn spray(&self, current: Anchor, frame: &mut crate::particles::Frame) {
        let Some(flow) = &self.flow else { return };
        let offset = Vec3::new(flow.offset.x, self.anchor.pose.altitude_meters as f32, flow.offset.y);
        let rotation = self.anchor.rotation_to(current).as_quat();
        for d in flow.waves.drops() {
            let position = self.anchor.point_in(current, (d.position-offset).as_dvec3()).as_vec3();
            let stretch = 1. + 0.15*d.velocity.length() + 1.48*(-32.*d.age).exp()
                + 0.08*(64.*d.age + d.light*56.).sin();
            let material = frame.start_weather();
            frame.channel_drops += 1;
            frame.samples.push(crate::particles::Sample {
                position: position.to_array(), velocity: (rotation*d.velocity).to_array(),
                color: [0.79, 0.90, 0.95, d.light], size: 2.*d.radius*stretch,
                aspect: stretch.powf(-1.5), angle: 0., softness: 0.4, align_velocity: true,
                rain_streak: false, snowflake: false, age: d.age, material,
            });
        }
    }

    pub(super) fn gpu(&self, current: Anchor, s: &Surfaces, tick: u64) -> Gpu {
        let mut gpu = Gpu::zeroed();
        gpu.optics(s);
        gpu.snow_tracks = self.tracks.mapping();
        let q = self.anchor.rotation_to(current).as_quat();
        let p = current.origin_in(self.anchor).as_vec3();
        gpu.axis_x = (q * Vec3::X).extend(p.x - self.origin.x).to_array();
        gpu.axis_z = (q * Vec3::Z).extend(p.z - self.origin.y).to_array();
        let levels = self.open.levels(s);
        // Column::step scales catch, capacity and thaw by projected cover.
        // With one weather field the normalized depth is therefore exactly
        // the full crown column, including for branches beyond this patch.
        let ground = s.snow.coverage(self.reference.total());
        let crown = s.snow.coverage(self.reference.canopy);
        gpu.origin = [self.origin.x, self.origin.y, ground, crown];
        let depth = deposit::depth(self.reference.canopy, s.snow.density_kg_m3);
        let relief = s.snow.branch_relief_mm * 0.001;
        gpu.crown = (q * Vec3::Y).extend(depth.min(relief) as f32).to_array();
        gpu.sky_cover = self.sky_cover;
        gpu.water = [
            SPACING,
            (tick % 36000) as f32 / 60.,
            s.impacts * (self.rate / 24.).min(1.),
            // Uniform shortcut for dry scenes and cold, powder-only snow.
            if levels.iter().any(|&v| v > 0.) {
                1.
            } else {
                0.
            },
        ];
        if let Some(f) = &self.flow
            && !f.levels.is_empty()
        {
            gpu.levels = f.mapping();
            gpu.wave_map = f.waves.mapping(f.offset);
            gpu.wave_body = f.waves.body(f.offset);
            for (dst, src) in gpu.runoff.iter_mut().zip(f.atlas.chunks_exact(N / 4)) {
                dst.copy_from_slice(src);
            }
            if f.totals.surface_m3 > 0. || f.totals.soil_m3 > 0. {
                gpu.water[3] = 1.;
            }
        }
        for (i, r) in s.profiles.entries().iter().enumerate() {
            gpu.profiles[i] = [levels[i], r.darkening, r.roughness, r.sheen];
        }
        for (i, c) in self.cells.iter().enumerate() {
            let wet = c.film.levels(s);
            let mut bytes = [
                wet[0],
                wet[3],
                if s.puddles { pool_coverage(c, s) } else { 0. },
                0.,
            ]
            .map(|v| (v * 255.).round() as u8);
            bytes[3] = (wet[1] * 15.).round() as u8 | (((wet[4] * 15.).round() as u8) << 4);
            let packed = u32::from_le_bytes(bytes);
            gpu.cells[i / 4][i % 4] = packed;
            if packed != 0 {
                gpu.water[3] = 1.;
            }
            if ground > 0. {
                let soil = if c.height.is_finite() {
                    s.snow.coverage(c.snow.ground)
                } else {
                    ground
                };
                let byte = (soil * 255.).round() as u32;
                gpu.snow_cells[i / 16][i / 4 % 4] |= byte << (8 * (i % 4));
                if byte != (ground * 255.).round() as u32 {
                    gpu.snow_color[3] = 1.;
                }
            }
        }
        gpu
    }
}
fn pool_coverage(site: &Site, s: &Surfaces) -> f32 {
    match s.puddle_model {
        PuddleModel::Visual => (site.film.pool_mm / 1.25).min(1.),
        PuddleModel::Earthwork => {
            // Earthwork leaves a stationary film below the flow threshold.
            // Show it in the low parts of the sub-cell surface as well as
            // the mobile sheet. This mapping never feeds back into depth.
            let limit = water::WET * 1000.;
            let film = (site.film.pool_mm / limit).min(1.);
            let mobile = (site.film.pool_mm - limit).max(0.);
            (film * film * site.retention * 0.85 + mobile / 2.).min(1.)
        }
    }
}
fn through(site: &Site, s: &Surfaces) -> f32 {
    1. - (1. - site.exposure) * s.interception
}

pub(super) struct Contacts<'a> {
    pub patch: &'a Patch,
    pub current: Anchor,
    pub settings: &'a Surfaces,
}
impl Receiver for Contacts<'_> {
    fn at(&self, point: DVec3) -> Option<Contact> {
        let p = self.current.point_in(self.patch.anchor, point).as_vec3();
        let site = self.patch.site(Vec2::new(p.x, p.z))?;
        let offset = point.y - f64::from(p.y);
        Some(Contact {
            ground_y: offset
                + site.height as f64
                + if self.patch.flow.is_some() {
                    f64::from(site.film.pool_mm) * 0.001
                } else {
                    0.
                },
            grass_m: (f64::from(site.grass)
                - deposit::depth(site.snow.ground, self.settings.snow.density_kg_m3))
            .max(0.),
            exposure: through(site, self.settings),
            pool: pool_coverage(site, self.settings),
            canopy_y: offset + site.crown as f64,
        })
    }
}
