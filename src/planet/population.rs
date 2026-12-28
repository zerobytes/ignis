//! Ecological plant populations on the planet surface.
//!
//! Placement is deterministic for fixed parameters, planet and habitat inputs.
//! The project stores the rules. On a jittered tangent grid each species
//! competes for a cell according to its niche and local conditions.
use super::{Pose, Sampler, residency::Anchor, runtime};
use crate::{
    meshes,
    model::{Result, invalid},
};
use glam::{DQuat, DVec2, DVec3, Quat, Vec3};
use serde::{Deserialize, Serialize};

pub const MAX_POPULATIONS: usize = 8;
pub const MAX_SPECIES: usize = 16;
const MAX_VARIANTS: usize = 8;
pub const MAX_PLANTS: usize = 2_000_000;
const MAX_CELLS: f64 = 64_000_000.;

/// A trapezoid: zero below `[0]`, rising to one at `[1]`, one until `[2]`,
/// falling to zero at `[3]`.
pub(super) type Band = [f64; 4];
const EVERYWHERE: Band = [f64::MIN, f64::MIN, f64::MAX, f64::MAX];

#[derive(Clone, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Population {
    pub seed: u32,
    pub center: Pose,
    pub radius_meters: f64,
    /// Side of the jittered grid cell; at most one plant per cell.
    pub spacing_meters: f64,
    pub view_distance_meters: f64,
    #[serde(default)]
    pub burial_meters: f64,
    pub cover: Cover,
    /// Fraction of grass removed where the canopy is densest; 0 keeps it all.
    #[serde(default)]
    pub grass_shade: f64,
    #[serde(default = "default_relief_radius")]
    pub relief_radius_meters: f64,
    pub species: Vec<Species>,
}
fn default_relief_radius() -> f64 {
    120.
}
/// A smooth large-scale field in 0..1. Species read it through their niche:
/// trees where it is high, shrubs at its edges, lone trees where it is low.
#[derive(Clone, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Cover {
    pub period_meters: f64,
    #[serde(default = "default_octaves")]
    pub octaves: u8,
    /// Domain warp in periods; bends the field's shapes so edges meander.
    #[serde(default)]
    pub warp: f64,
}
fn default_octaves() -> u8 {
    4
}
#[derive(Clone, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Species {
    /// Index of a template prop in the environment.
    pub prop: usize,
    /// Further template props of the same species: other individuals, drawn
    /// evenly with `prop` so neighbors are not copies of one tree.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub variants: Vec<usize>,
    /// Expected share of grid cells occupied where the niche is fully met.
    pub occupancy: f64,
    pub scale: [f64; 2],
    #[serde(default)]
    pub niche: Niche,
    /// Period of the species' own patch field; 0 disables patches.
    #[serde(default)]
    pub patch_meters: f64,
    /// Color variation, a factor range around one.
    #[serde(default = "default_tint")]
    pub tint: [f64; 2],
}
fn default_tint() -> [f64; 2] {
    [1., 1.]
}
#[derive(Clone, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Niche {
    /// Restrict roots to the dry fringe of a regional watershed.
    #[serde(default)]
    pub riparian: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub habitat: Option<super::habitat::Response>,
    #[serde(default = "everywhere")]
    pub altitude_meters: Band,
    /// Full at or below `[0]` degrees, zero at or above `[1]`.
    #[serde(default = "flat_to_cliff")]
    pub slope_degrees: [f64; 2],
    /// Height above the mean of a ring at `relief_radius_meters`: negative in
    /// hollows and valleys (wet), positive on spurs and ridges (dry).
    #[serde(default = "everywhere")]
    pub relief_meters: Band,
    #[serde(default = "everywhere")]
    pub cover: Band,
}
fn everywhere() -> Band {
    EVERYWHERE
}
fn flat_to_cliff() -> [f64; 2] {
    [90., 90.]
}
impl Default for Niche {
    fn default() -> Self {
        Self {
            riparian: false,
            habitat: None,
            altitude_meters: EVERYWHERE,
            slope_degrees: flat_to_cliff(),
            relief_meters: EVERYWHERE,
            cover: EVERYWHERE,
        }
    }
}
pub(crate) fn band(b: Band, v: f64) -> f64 {
    if v < b[0] || v > b[3] {
        0.
    } else if v < b[1] {
        smooth((v - b[0]) / (b[1] - b[0]))
    } else if v > b[2] {
        smooth((b[3] - v) / (b[3] - b[2]))
    } else {
        1.
    }
}
fn smooth(t: f64) -> f64 {
    let t = t.clamp(0., 1.);
    t * t * (3. - 2. * t)
}
pub(crate) fn valid_band(b: Band) -> bool {
    b.iter().all(|v| !v.is_nan()) && b[0] <= b[1] && b[1] <= b[2] && b[2] <= b[3]
}

impl Population {
    pub fn validate(&self, templates: &[bool]) -> Result<()> {
        let finite = [
            self.radius_meters,
            self.spacing_meters,
            self.view_distance_meters,
            self.burial_meters,
            self.grass_shade,
            self.relief_radius_meters,
            self.cover.period_meters,
            self.cover.warp,
        ];
        let cells = (2. * self.radius_meters / self.spacing_meters).powi(2);
        if finite.iter().any(|v| !v.is_finite())
            || !(1. ..=100_000.).contains(&self.radius_meters)
            || !(0.5..=1000.).contains(&self.spacing_meters)
            || !(1. ..=50_000.).contains(&self.view_distance_meters)
            || !(0. ..=5.).contains(&self.burial_meters)
            || !(0. ..=1.).contains(&self.grass_shade)
            || !(4. ..=5000.).contains(&self.relief_radius_meters)
            || !(10. ..=200_000.).contains(&self.cover.period_meters)
            || !(1..=8).contains(&self.cover.octaves)
            || !(0. ..=2.).contains(&self.cover.warp)
            || cells > MAX_CELLS
        {
            return Err(invalid(
                "Population requires finite radius, spacing, view distance, burial, relief radius and cover within bounds (at most 64M grid cells)",
            ));
        }
        if self.species.is_empty() || self.species.len() > MAX_SPECIES {
            return Err(invalid("Population requires 1..16 species"));
        }
        for s in &self.species {
            let n = &s.niche;
            if let Some(response) = &n.habitat {
                response.validate()?;
            }
            if templates.get(s.prop) != Some(&true)
                || s.variants.len() > MAX_VARIANTS
                || s.variants.iter().any(|v| templates.get(*v) != Some(&true))
                || !s.occupancy.is_finite()
                || !(0. ..=1.).contains(&s.occupancy)
                || s.scale
                    .iter()
                    .any(|v| !v.is_finite() || !(0.01..=100.).contains(v))
                || s.scale[0] > s.scale[1]
                || s.tint
                    .iter()
                    .any(|v| !v.is_finite() || !(0. ..=4.).contains(v))
                || s.tint[0] > s.tint[1]
                || !s.patch_meters.is_finite()
                || !(s.patch_meters == 0. || (4. ..=100_000.).contains(&s.patch_meters))
                || !valid_band(n.altitude_meters)
                || !valid_band(n.relief_meters)
                || !valid_band(n.cover)
                || n.slope_degrees.iter().any(|v| !(0. ..=90.).contains(v))
                || n.slope_degrees[0] > n.slope_degrees[1]
            {
                return Err(invalid(
                    "Population species requires a template prop (and at most 8 template variants), occupancy 0..1, ordered scale/tint ranges, a patch period of 0 or 4..100000 m and ordered niche bands",
                ));
            }
        }
        Ok(())
    }
}

/// One grown plant, in the planet frame.
#[derive(Clone, Copy)]
pub(super) struct Plant {
    pub unit: DVec3,
    pub height: f64,
    pub yaw: f32,
    pub scale: f32,
    pub tint: f32,
    pub species: u8,
    /// Index into the population's templates: each species' prop, then its variants.
    pub template: u8,
}
pub(super) struct Grown {
    pub plants: Vec<Plant>,
    pub candidates: usize,
    pub per_species: Vec<usize>,
}

fn hash(mut x: u64) -> u64 {
    x ^= x >> 33;
    x = x.wrapping_mul(0xff51_afd7_ed55_8ccd);
    x ^= x >> 33;
    x = x.wrapping_mul(0xc4ce_b9fe_1a85_ec53);
    x ^ (x >> 33)
}
fn key(seed: u32, a: i64, b: i64, salt: u64) -> u64 {
    hash(u64::from(seed) ^ hash((a as u64) ^ hash((b as u64) ^ hash(salt))))
}
fn unit(seed: u32, a: i64, b: i64, salt: u64) -> f64 {
    (key(seed, a, b, salt) >> 11) as f64 / (1u64 << 53) as f64
}
fn value(p: DVec2, seed: u32, salt: u64) -> f64 {
    let c = p.floor();
    let t = p - c;
    let (x, z) = (c.x as i64, c.y as i64);
    let s = DVec2::new(smooth(t.x), smooth(t.y));
    let a = unit(seed, x, z, salt);
    let b = unit(seed, x + 1, z, salt);
    let c0 = unit(seed, x, z + 1, salt);
    let d = unit(seed, x + 1, z + 1, salt);
    let top = a + (b - a) * s.x;
    let bottom = c0 + (d - c0) * s.x;
    top + (bottom - top) * s.y
}
/// Fractal value noise normalized to roughly 0..1, with soft contrast.
fn fbm(p: DVec2, octaves: u8, seed: u32, salt: u64) -> f64 {
    let (mut sum, mut weight, mut total, mut q) = (0., 1., 0., p);
    for o in 0..octaves {
        sum += value(q, seed, salt.wrapping_add(u64::from(o) * 7919)) * weight;
        total += weight;
        weight *= 0.5;
        q = q * 2.03 + DVec2::splat(17.3);
    }
    // Sums of uniforms cluster around the middle; stretch them back out.
    smooth((sum / total - 0.5) * 1.8 + 0.5)
}

/// The population's cover field at tangent-plane coordinates.
pub(super) fn cover_at(p: &Population, x: f64, z: f64) -> f64 {
    let q = DVec2::new(x, z) / p.cover.period_meters;
    let warp = DVec2::new(
        fbm(q * 0.7 + DVec2::splat(31.), 2, p.seed, 11),
        fbm(q * 0.7 + DVec2::splat(57.), 2, p.seed, 13),
    ) - DVec2::splat(0.5);
    fbm(q + warp * (2. * p.cover.warp), p.cover.octaves, p.seed, 5)
}
/// Share of grass that survives under this population's canopy at `unit`.
pub(super) fn grass_light(p: &Population, anchor: Anchor, unit: DVec3, riparian: bool) -> f64 {
    if p.grass_shade == 0. {
        return 1.;
    }
    let local = anchor.project(unit, 0.);
    if local.x * local.x + local.z * local.z > p.radius_meters * p.radius_meters {
        return 1.;
    }
    let cover = cover_at(p, local.x, local.z);
    let full: f64 = p.species.iter().map(|s| s.occupancy).sum::<f64>().min(1.);
    let here: f64 = p
        .species
        .iter()
        .filter(|s| !s.niche.riparian || riparian)
        .map(|s| s.occupancy * band(s.niche.cover, cover))
        .sum::<f64>()
        .min(1.);
    1. - p.grass_shade * (here / full.max(1e-9))
}

struct Site<'a> {
    sampler: &'a Sampler,
    anchor: Anchor,
}
impl Site<'_> {
    fn at(&self, x: f64, z: f64) -> (DVec3, f64) {
        let (u, _) = self.anchor.unproject(DVec3::new(x, 0., z));
        (u, self.sampler.height(u))
    }
}

pub(super) fn grow(
    population: &Population,
    runtime: &runtime::Config,
    habitat: Option<&super::habitat::Field>,
) -> Result<(Anchor, Grown)> {
    let habitat = habitat.filter(|_| population.species.iter().any(|s| s.niche.habitat.is_some()));
    let anchor = Anchor::new(&runtime.document, population.center)?;
    let sampler = Sampler::new(&runtime.document)?;
    let p = population;
    let n = (p.radius_meters / p.spacing_meters).ceil() as i64;
    let rows: Vec<i64> = (-n..n).collect();
    let threads = std::thread::available_parallelism()
        .map_or(4, |v| v.get())
        .min(16);
    let chunk = rows.len().div_ceil(threads).max(1);
    let site = Site {
        sampler: &sampler,
        anchor,
    };
    let max_occupancy: f64 = p.species.iter().map(|s| s.occupancy).sum::<f64>().min(1.);
    let first: Vec<usize> = p
        .species
        .iter()
        .scan(0, |next, s| {
            let at = *next;
            *next += 1 + s.variants.len();
            Some(at)
        })
        .collect();
    let first = &first;
    let results: Vec<(Vec<Plant>, usize)> = std::thread::scope(|scope| {
        let handles: Vec<_> = rows
            .chunks(chunk)
            .map(|rows| {
                let site = &site;
                scope.spawn(move || {
                    let mut out = vec![];
                    let mut candidates = 0;
                    let mut suit = vec![0.; p.species.len()];
                    for &iz in rows {
                        for ix in -n..n {
                            let jx = unit(p.seed, ix, iz, 1);
                            let jz = unit(p.seed, ix, iz, 2);
                            let x = (ix as f64 + 0.1 + 0.8 * jx) * p.spacing_meters;
                            let z = (iz as f64 + 0.1 + 0.8 * jz) * p.spacing_meters;
                            if x * x + z * z > p.radius_meters * p.radius_meters {
                                continue;
                            }
                            candidates += 1;
                            let roll = unit(p.seed, ix, iz, 3);
                            if roll >= max_occupancy {
                                continue;
                            }
                            let cover = cover_at(p, x, z);
                            // Cheap rejection by cover before any terrain sampling.
                            let mut bound = 0.;
                            for (s, out) in p.species.iter().zip(&mut suit) {
                                *out = s.occupancy * band(s.niche.cover, cover);
                                bound += *out;
                            }
                            if roll >= bound.min(1.) {
                                continue;
                            }
                            let u = site.anchor.unproject(DVec3::new(x, 0., z)).0;
                            let map = site.sampler.hydro.as_ref();
                            let riparian = map.is_some_and(|m| m.riparian(u));
                            if !riparian && p.species.iter().all(|s| s.niche.riparian) {
                                continue;
                            }
                            let h = site.sampler.height(u);
                            let water = map.map(|m| m.water(u, h)).unwrap_or_default();
                            if water.depth_m > 0.08 {
                                continue;
                            }
                            let d = (p.spacing_meters * 0.5).clamp(1., 8.);
                            let gx = site.at(x + d, z).1 - site.at(x - d, z).1;
                            let gz = site.at(x, z + d).1 - site.at(x, z - d).1;
                            let slope =
                                (DVec2::new(gx, gz).length() / (2. * d)).atan().to_degrees();
                            let r = p.relief_radius_meters;
                            let ring = (site.at(x + r, z).1
                                + site.at(x - r, z).1
                                + site.at(x, z + r).1
                                + site.at(x, z - r).1)
                                * 0.25;
                            let relief = h - ring;
                            let sample = habitat.map(|field| field.sample(u));
                            let mut total = 0.;
                            for (s, out) in p.species.iter().zip(&mut suit) {
                                let ni = &s.niche;
                                let slope_fit = 1.
                                    - smooth(
                                        (slope - ni.slope_degrees[0])
                                            / (ni.slope_degrees[1] - ni.slope_degrees[0]).max(1e-6),
                                    );
                                let mut v = *out
                                    * band(ni.altitude_meters, h)
                                    * band(ni.relief_meters, relief)
                                    * slope_fit;
                                if ni.riparian {
                                    if !riparian || water.depth_m > 0. {
                                        v = 0.;
                                    } else if let Some(bed) = water.bed {
                                        v *= 1. - smooth(f64::from(bed.cover));
                                    }
                                }
                                if let (Some(profile), Some(sample)) = (&ni.habitat, &sample) {
                                    v *= profile.fit(sample);
                                }
                                if s.patch_meters > 0. && v > 0. {
                                    let salt = 100 + s.prop as u64 * 31;
                                    v *= 0.15
                                        + 1.7
                                            * fbm(
                                                DVec2::new(x, z) / s.patch_meters,
                                                3,
                                                p.seed,
                                                salt,
                                            );
                                }
                                *out = v;
                                total += v;
                            }
                            if roll >= total.min(1.) || total <= 0. {
                                continue;
                            }
                            let mut pick = unit(p.seed, ix, iz, 4) * total;
                            let mut species = 0;
                            for (i, v) in suit.iter().enumerate() {
                                species = i;
                                if pick < *v {
                                    break;
                                }
                                pick -= v;
                            }
                            let s = &p.species[species];
                            let t = unit(p.seed, ix, iz, 6);
                            // Plants in better ground grow a little larger.
                            let vigor = (suit[species] / s.occupancy.max(1e-6)).clamp(0., 1.);
                            let scale = s.scale[0]
                                + (s.scale[1] - s.scale[0]) * (0.6 * t + 0.4 * vigor * t.sqrt());
                            out.push(Plant {
                                unit: u,
                                height: h - p.burial_meters,
                                yaw: (unit(p.seed, ix, iz, 7) * std::f64::consts::TAU) as f32,
                                scale: scale as f32,
                                tint: (s.tint[0]
                                    + (s.tint[1] - s.tint[0]) * unit(p.seed, ix, iz, 8))
                                    as f32,
                                species: species as u8,
                                template: (first[species]
                                    + ((unit(p.seed, ix, iz, 9) * (1 + s.variants.len()) as f64)
                                        as usize)
                                        .min(s.variants.len()))
                                    as u8,
                            });
                        }
                    }
                    (out, candidates)
                })
            })
            .collect();
        handles
            .into_iter()
            .map(|h| h.join().expect("population worker"))
            .collect()
    });
    let mut plants = vec![];
    let mut candidates = 0;
    for (p, c) in results {
        plants.extend(p);
        candidates += c;
        if plants.len() > MAX_PLANTS {
            return Err(invalid(
                "Population exceeds 2M plants; raise spacing or lower occupancy",
            ));
        }
    }
    let mut per_species = vec![0; p.species.len()];
    for plant in &plants {
        per_species[usize::from(plant.species)] += 1;
    }
    Ok((
        anchor,
        Grown {
            plants,
            candidates,
            per_species,
        },
    ))
}

/// Emit the population's plants within view of `current` as instances of the
/// template resources, in the current local frame.
#[allow(clippy::too_many_arguments)]
pub(super) fn append(
    index: usize,
    population: &Population,
    grown: &Grown,
    current: Anchor,
    distance: f64,
    templates: &[&meshes::Document],
    out: &mut meshes::Document,
    next: &mut usize,
) {
    use std::fmt::Write;
    let limit = distance.min(population.view_distance_meters);
    let limit2 = limit * limit;
    let to_local = current.basis.transpose();
    let up = current.basis.y_axis;
    for (n, plant) in grown.plants.iter().enumerate() {
        // Cheap angular rejection before projecting.
        let chord = (plant.unit - up).length() * current.radius;
        if chord > limit + 64. {
            continue;
        }
        let base = current.project(plant.unit, plant.height);
        if base.x * base.x + base.z * base.z > limit2 {
            continue;
        }
        let local_up = to_local * plant.unit;
        let q = (DQuat::from_rotation_arc(DVec3::Y, local_up)
            * DQuat::from_rotation_y(f64::from(plant.yaw)))
        .as_quat();
        let origin = base.as_vec3();
        let template = templates[usize::from(plant.template)];
        for (k, source) in template.instances.iter().enumerate() {
            let s = plant.scale;
            if *next == out.instances.len() {
                out.instances.push(source.clone());
            }
            let i = &mut out.instances[*next];
            *next += 1;
            i.id.clear();
            write!(i.id, "pop{index}_{n}_{k}").expect("writing to a String");
            i.asset.clone_from(&source.asset);
            i.position = (origin + q * (Vec3::from(source.position) * s)).to_array();
            i.rotation = (q * Quat::from_array(source.rotation)).normalize().to_array();
            i.scale = source.scale * s;
            i.color = source.color.map(|c| (c * plant.tint).min(1.));
            i.playback = None;
            i.attachment = None;
        }
    }
}
