//! The planet's rolling surface sample. Only this adapter deals with anchors,
//! terrain support and canopy placements. No world-sized grids or GPU readback.
use super::{grass, residency::Anchor, runtime::World};
use crate::weather::{
    Control,
    surface::{Contact, Film, Receiver, Surfaces},
};
use bytemuck::{Pod, Zeroable};
use glam::{DVec3, Vec2, Vec3};
use serde::Serialize;

const SIDE: usize = 32;
const N: usize = SIDE * SIDE;
const SPACING: f32 = 0.75;
const HALF: f32 = SIDE as f32 * SPACING * 0.5;

#[derive(Clone, Copy)]
struct Site {
    height: f32,
    exposure: f32,
    crown: f32,
    retention: f32,
    grass: f32,
    film: Film,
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
        }
    }
}
#[derive(Clone, Copy, Serialize)]
pub struct Reading {
    pub soil: f32,
    pub bark: f32,
    pub leaf: f32,
    pub grass: f32,
    pub stone: f32,
    pub exposure: f32,
    pub puddle_mm: f32,
    pub puddle_cells: usize,
    pub deepest: Option<[f32; 3]>,
    pub rain_mm_h: f32,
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
}

pub(super) struct Patch {
    anchor: Anchor,
    origin: Vec2,
    cells: Vec<Site>,
    open: Film,
    rate: f32,
}
impl Patch {
    pub fn new(anchor: Anchor) -> Self {
        Self {
            anchor,
            origin: Vec2::ZERO,
            cells: Vec::new(),
            open: Default::default(),
            rate: 0.,
        }
    }
    pub(super) fn is_new(&self) -> bool {
        self.cells.is_empty()
    }
    fn rebuild(&mut self, world: &World, centre: Vec2) {
        let snap = SPACING * 4.;
        let origin = (centre / snap).round() * snap - Vec2::splat(HALF);
        let mut heights = vec![f32::NAN; N];
        let mut slopes = vec![0.; N];
        let q = world.anchor.rotation_to(self.anchor);
        let offset = world.anchor.origin_in(self.anchor);
        let bounds = Vec3::new(HALF + 5., 80., HALF + 5.);
        for surface in &world.surfaces {
            if let Some(triangles) = surface.triangles(-bounds, bounds) {
                for tri in triangles {
                    let p = tri.map(|xyz| q * Vec3::from(xyz).as_dvec3() + offset);
                    grass::raster_triangle(
                        p,
                        origin.to_array(),
                        SPACING,
                        SIDE,
                        &mut heights,
                        &mut slopes,
                        Vec3::Y,
                    );
                }
            }
        }
        let mut cells = vec![Site::default(); N];
        let shift = ((origin - self.origin) / SPACING).round().as_ivec2();
        let canopy = self.canopies(world, origin);
        for (i, site) in cells.iter_mut().enumerate() {
            let (x, z) = (i % SIDE, i / SIDE);
            let y = heights[i];
            if !y.is_finite() {
                continue;
            }
            site.height = y;
            let pos = origin + (Vec2::new(x as f32, z as f32) + Vec2::splat(0.5)) * SPACING;
            let local = DVec3::new(pos.x as f64, y as f64, pos.y as f64);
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
                        .map_or(1., |env| env.grass_coverage(unit));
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
            } else {
                site.film = self.open;
                site.film.pool_mm *= site.retention * site.exposure;
                for k in [0, 1, 3, 4] {
                    site.film.amounts[k] *= site.exposure;
                }
            }
        }
        self.origin = origin;
        self.cells = cells;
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
            if r > 0. && (pos - centre).abs().max_element() < HALF + r {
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
        elapsed: f32,
    ) {
        let e = control.event;
        let settings = &e.surfaces;
        let current = world.anchor.origin_in(self.anchor);
        let mut centre = Vec2::new(current.x as f32, current.z as f32);
        if current.length() > 256. {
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
        let time = tick as f64 / 60.;
        self.rate = if control.enabled {
            (e.intensity_at(time) * (1. - e.solid(air))) as f32
        } else {
            0.
        };
        let rain = self.rate * elapsed / 3600.;
        let dry = elapsed
            * (0.2 + 1.6 * (1. - e.humidity as f32))
            * (1. + 0.024 * wind.min(50.))
            * (1. + (air as f32 - 15.) * 0.022).clamp(0.2, 3.);
        self.open.step(settings, rain, dry, 1., 1.);
        for site in &mut self.cells {
            if site.height.is_finite() {
                site.film
                    .step(settings, rain, dry, through(site, settings), site.retention);
            }
        }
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
        let cell = self.site(Vec2::new(p.x, p.z))?;
        let [soil, bark, leaf, grass, stone] = cell.film.levels(s);
        Some(Reading {
            soil,
            bark,
            leaf,
            grass,
            stone,
            exposure: through(cell, s),
            puddle_mm: if s.puddles { cell.film.pool_mm } else { 0. },
            puddle_cells: self
                .cells
                .iter()
                .filter(|c| s.puddles && c.film.pool_mm > 0.1)
                .count(),
            deepest: self
                .cells
                .iter()
                .enumerate()
                .filter(|(_, site)| s.puddles && site.film.pool_mm > 0.1)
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
        })
    }
    pub(super) fn gpu(&self, current: Anchor, s: &Surfaces, tick: u64) -> Gpu {
        let mut gpu = Gpu::zeroed();
        let q = self.anchor.rotation_to(current).as_quat();
        let p = current.origin_in(self.anchor).as_vec3();
        gpu.axis_x = (q * Vec3::X).extend(p.x - self.origin.x).to_array();
        gpu.axis_z = (q * Vec3::Z).extend(p.z - self.origin.y).to_array();
        let levels = self.open.levels(s);
        gpu.origin = [self.origin.x, self.origin.y, 0., 0.];
        gpu.water = [
            SPACING,
            (tick % 36000) as f32 / 60.,
            s.impacts * (self.rate / 24.).min(1.),
            self.open.pool_mm,
        ];
        for (i, r) in s.profiles.entries().iter().enumerate() {
            gpu.profiles[i] = [levels[i], r.darkening, r.roughness, r.sheen];
        }
        for (i, c) in self.cells.iter().enumerate() {
            let wet = c.film.levels(s);
            let mut bytes = [
                wet[0],
                wet[3],
                if s.puddles {
                    (c.film.pool_mm / 1.25).min(1.)
                } else {
                    0.
                },
                0.,
            ]
            .map(|v| (v * 255.).round() as u8);
            bytes[3] = (wet[1] * 15.).round() as u8 | (((wet[4] * 15.).round() as u8) << 4);
            gpu.cells[i / 4][i % 4] = u32::from_le_bytes(bytes);
        }
        gpu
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
            ground_y: offset + site.height as f64,
            grass_m: site.grass as f64,
            exposure: through(site, self.settings),
            pool: (site.film.pool_mm / 1.25).min(1.),
            canopy_y: offset + site.crown as f64,
        })
    }
}
