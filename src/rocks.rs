//! Procedural rocks: seeded recipes for every kind of stone, from pebbles to
//! outcrops. One recipe gives a render mesh and convex collision parts; the
//! same recipe serves granular templates (loose stones) and scene meshes
//! (fixed rocks). Pure data in, geometry out: no scene state.
use crate::meshes::Geometry;
use crate::model::{Result, invalid};
use glam::{Quat, Vec3};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

pub const MAX_DETAIL: u8 = 5;
pub const MAX_FRACTURES: u8 = 32;
pub const MAX_PARTS: u8 = 24;
pub const MAX_SIZE_M: f32 = 200.;

#[derive(Debug, Clone, Copy, Serialize, Deserialize, JsonSchema, PartialEq, Eq, Hash)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    /// Small, smooth, slightly flattened.
    Pebble,
    /// Small, angular, few facets.
    Gravel,
    /// Large, rounded mass with a few broken faces.
    Boulder,
    /// Flat plate with planar top and bottom.
    Slab,
    /// Sharp, freshly broken fragments (talus).
    Scree,
    /// Water-worn: very round and flat.
    RiverStone,
    /// Polygonal prisms (columnar jointing); `parts` columns per cluster.
    BasaltColumn,
    /// Prisms with pointed tips; `parts` crystals radiating from a base.
    Crystal,
    /// Large bedded mass with ledges and fractures (fixed scenery).
    Outcrop,
}

/// A rock recipe. Every field except `kind` is optional and falls back to the
/// kind's preset, so `{"kind":"boulder","seed":3}` is a complete recipe.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Recipe {
    pub kind: Kind,
    #[serde(default)]
    pub seed: u64,
    /// Overall extents in metres (x, y up, z) before noise.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size: Option<[f32; 3]>,
    /// 0 boxy/angular silhouette .. 1 ellipsoidal.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub roundness: Option<f32>,
    /// Planar breaks cut into the mass (0..32).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fractures: Option<u8>,
    /// How deep breaks cut, as a fraction of the size (0..0.6).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fracture_depth: Option<f32>,
    /// Rounds broken edges, as by weathering or water (0..1).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub erosion: Option<f32>,
    /// Surface displacement as a fraction of the size (0..0.3).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub noise: Option<f32>,
    /// Noise features across the rock (0.5..16).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub noise_scale: Option<f32>,
    /// Bedding strata: ledge inset as a fraction of the size (0..0.4).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub layers: Option<f32>,
    /// Number of strata when `layers` > 0 (1..32).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub strata: Option<u8>,
    /// Polygon sides for columns and crystals (3..12).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sides: Option<u8>,
    /// Columns or crystals in one cluster (1..24); ignored by other kinds.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parts: Option<u8>,
    /// Mesh resolution 0..5 (level of detail; 3 is about 640 vertices for a mass).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<u8>,
}

/// A recipe with every preset filled in.
#[derive(Debug, Clone, Copy, Serialize, JsonSchema, PartialEq)]
pub struct Params {
    pub kind: Kind,
    pub seed: u64,
    pub size: [f32; 3],
    pub roundness: f32,
    pub fractures: u8,
    pub fracture_depth: f32,
    pub erosion: f32,
    pub noise: f32,
    pub noise_scale: f32,
    pub layers: f32,
    pub strata: u8,
    pub sides: u8,
    pub parts: u8,
    pub detail: u8,
}

fn preset(kind: Kind) -> Params {
    let p = |size: [f32; 3], roundness, fractures, fracture_depth, erosion, noise, detail| Params {
        kind,
        seed: 0,
        size,
        roundness,
        fractures,
        fracture_depth,
        erosion,
        noise,
        noise_scale: 3.,
        layers: 0.,
        strata: 1,
        sides: 6,
        parts: 1,
        detail,
    };
    match kind {
        Kind::Pebble => p([0.06, 0.035, 0.05], 0.95, 0, 0., 0.7, 0.03, 2),
        Kind::Gravel => p([0.03, 0.022, 0.026], 0.3, 6, 0.3, 0.1, 0.02, 1),
        Kind::Boulder => p([1.4, 1.0, 1.2], 0.6, 6, 0.2, 0.25, 0.1, 3),
        Kind::Slab => Params {
            layers: 0.04,
            strata: 3,
            ..p([1.2, 0.18, 0.9], 0.2, 5, 0.25, 0.15, 0.03, 3)
        },
        Kind::Scree => p([0.35, 0.2, 0.28], 0.25, 9, 0.35, 0.05, 0.03, 2),
        Kind::RiverStone => p([0.3, 0.12, 0.22], 1.0, 0, 0., 0.9, 0.015, 3),
        Kind::BasaltColumn => Params {
            parts: 7,
            ..p([1.6, 3.0, 1.6], 0., 2, 0.12, 0.05, 0.01, 2)
        },
        Kind::Crystal => Params {
            parts: 5,
            noise_scale: 1.,
            ..p([0.3, 0.5, 0.3], 0., 1, 0.1, 0., 0., 1)
        },
        Kind::Outcrop => Params {
            layers: 0.12,
            strata: 6,
            noise_scale: 4.,
            ..p([8., 4., 6.], 0.45, 10, 0.3, 0.2, 0.06, 4)
        },
    }
}

impl Recipe {
    pub fn resolve(&self) -> Params {
        let base = preset(self.kind);
        Params {
            kind: self.kind,
            seed: self.seed,
            size: self.size.unwrap_or(base.size),
            roundness: self.roundness.unwrap_or(base.roundness),
            fractures: self.fractures.unwrap_or(base.fractures),
            fracture_depth: self.fracture_depth.unwrap_or(base.fracture_depth),
            erosion: self.erosion.unwrap_or(base.erosion),
            noise: self.noise.unwrap_or(base.noise),
            noise_scale: self.noise_scale.unwrap_or(base.noise_scale),
            layers: self.layers.unwrap_or(base.layers),
            strata: self.strata.unwrap_or(base.strata),
            sides: self.sides.unwrap_or(base.sides),
            parts: self.parts.unwrap_or(base.parts),
            detail: self.detail.unwrap_or(base.detail),
        }
    }

    pub fn validate(&self) -> Result<()> {
        let p = self.resolve();
        let within = |v: f32, lo: f32, hi: f32| v.is_finite() && (lo..=hi).contains(&v);
        if !p.size.iter().all(|&s| within(s, 0.002, MAX_SIZE_M)) {
            return Err(invalid(format!(
                "Rock size must be 0.002..{MAX_SIZE_M} m on each axis"
            )));
        }
        if !within(p.roundness, 0., 1.)
            || !within(p.fracture_depth, 0., 0.6)
            || !within(p.erosion, 0., 1.)
            || !within(p.noise, 0., 0.3)
            || !within(p.noise_scale, 0.5, 16.)
            || !within(p.layers, 0., 0.4)
        {
            return Err(invalid(
                "Rock: roundness 0..1, fracture_depth 0..0.6, erosion 0..1, noise 0..0.3, noise_scale 0.5..16, layers 0..0.4",
            ));
        }
        if p.fractures > MAX_FRACTURES
            || !(1..=32).contains(&p.strata)
            || !(3..=12).contains(&p.sides)
            || !(1..=MAX_PARTS).contains(&p.parts)
            || p.detail > MAX_DETAIL
        {
            return Err(invalid(format!(
                "Rock: fractures 0..{MAX_FRACTURES}, strata 1..32, sides 3..12, parts 1..{MAX_PARTS}, detail 0..{MAX_DETAIL}"
            )));
        }
        Ok(())
    }

    /// Smooth normals suit worn stones; broken ones keep flat facets.
    pub fn smooth(&self) -> bool {
        let p = self.resolve();
        !matches!(p.kind, Kind::BasaltColumn | Kind::Crystal)
            && p.roundness >= 0.6
            && p.fractures <= 2
    }
}

/// Generated rock, centred on the origin of its bounding box, in metres.
pub struct Rock {
    pub geometry: Geometry,
    /// Convex pieces for collision; one for masses, one per column or crystal.
    pub parts: Vec<Vec<[f32; 3]>>,
}

impl Rock {
    pub fn extents(&self) -> [f32; 3] {
        let (min, max) = bounds(&self.geometry.positions);
        (max - min).to_array()
    }
}

pub fn generate(recipe: &Recipe) -> Result<Rock> {
    recipe.validate()?;
    let p = recipe.resolve();
    let mut random = Random::new(p.seed ^ (p.kind as u64).wrapping_mul(0x9e37_79b9_7f4a_7c15));
    let mut rock = match p.kind {
        Kind::BasaltColumn => columns(&p, &mut random),
        Kind::Crystal => crystals(&p, &mut random),
        _ => mass(&p, &mut random),
    };
    // Centre the bounding box on the origin, base at -extent/2.
    let (min, max) = bounds(&rock.geometry.positions);
    let center = (min + max) * 0.5;
    for v in &mut rock.geometry.positions {
        *v = (Vec3::from(*v) - center).to_array();
    }
    for part in &mut rock.parts {
        for v in part.iter_mut() {
            *v = (Vec3::from(*v) - center).to_array();
        }
    }
    rock.geometry.material_coordinates = Some(rock.geometry.positions.clone());
    rock.geometry.validate()?;
    Ok(rock)
}

fn bounds(points: &[[f32; 3]]) -> (Vec3, Vec3) {
    points.iter().fold(
        (Vec3::splat(f32::INFINITY), Vec3::splat(f32::NEG_INFINITY)),
        |(lo, hi), p| (lo.min(Vec3::from(*p)), hi.max(Vec3::from(*p))),
    )
}

/// A single mass: superellipsoid, strata, fractures, noise, erosion.
fn mass(p: &Params, random: &mut Random) -> Rock {
    let (directions, triangles) = icosphere(p.detail);
    let half = Vec3::from(p.size) * 0.5;
    let exponent = 2. + (1. - p.roundness) * 6.;
    let mut positions: Vec<Vec3> = directions
        .iter()
        .map(|d| {
            let r =
                (d.x.abs().powf(exponent) + d.y.abs().powf(exponent) + d.z.abs().powf(exponent))
                    .powf(-1. / exponent);
            *d * r * half
        })
        .collect();
    // Bedding: each stratum is inset horizontally by its own amount.
    if p.layers > 0. && p.strata > 1 {
        let insets: Vec<f32> = (0..p.strata).map(|_| random.unit()).collect();
        let thickness = p.size[1] / p.strata as f32;
        for v in &mut positions {
            let k = (((v.y + half.y) / thickness).floor() as i32).clamp(0, p.strata as i32 - 1)
                as usize;
            let scale = 1. - p.layers * insets[k];
            v.x *= scale;
            v.z *= scale;
        }
    }
    // Planar breaks: project everything beyond each plane onto it.
    let mean = (half.x + half.y + half.z) / 3.;
    for _ in 0..p.fractures {
        let mut normal = random.direction();
        if p.kind == Kind::Slab {
            // Slabs break across their edges, not through their faces.
            normal.y *= 0.25;
            normal = normal.normalize();
        }
        let support = positions
            .iter()
            .map(|v| v.dot(normal))
            .fold(f32::NEG_INFINITY, f32::max);
        let cut = support - p.fracture_depth * mean * 2. * (0.35 + 0.65 * random.unit());
        for v in &mut positions {
            let excess = v.dot(normal) - cut;
            if excess > 0. {
                *v -= normal * excess;
            }
        }
    }
    if p.kind == Kind::Slab {
        // Planar top and bottom.
        for v in &mut positions {
            v.y = v.y.clamp(-half.y * 0.82, half.y * 0.82);
        }
    }
    // Surface noise along the original direction.
    if p.noise > 0. {
        let seed = random.next();
        let frequency = p.noise_scale / mean.max(1e-4);
        for (v, d) in positions.iter_mut().zip(&directions) {
            let n = fbm(*v * frequency * 0.5, seed, 4);
            *v += *d * n * p.noise * mean * 2.;
        }
    }
    // Erosion: Laplacian smoothing rounds broken edges.
    let passes = (p.erosion * 8.).round() as usize;
    if passes > 0 {
        let neighbours = adjacency(positions.len(), &triangles);
        for _ in 0..passes {
            let previous = positions.clone();
            for (k, v) in positions.iter_mut().enumerate() {
                let n = &neighbours[k];
                if n.is_empty() {
                    continue;
                }
                let average =
                    n.iter().map(|&j| previous[j as usize]).sum::<Vec3>() / n.len() as f32;
                *v = v.lerp(average, 0.5);
            }
        }
    }
    let positions: Vec<[f32; 3]> = positions.iter().map(|v| v.to_array()).collect();
    Rock {
        parts: vec![positions.clone()],
        geometry: Geometry {
            positions,
            triangles,
            material_coordinates: None,
            material_edge: None,
        },
    }
}

/// Columnar basalt: packed prisms of varied height with tilted, broken tops.
fn columns(p: &Params, random: &mut Random) -> Rock {
    let size = Vec3::from(p.size);
    let count = p.parts as usize;
    // Hexagonal packing of column centres, nearest first.
    let mut centres = vec![(0i32, 0i32)];
    let mut ring = 1;
    while centres.len() < count {
        for side in 0..6 {
            for step in 0..ring {
                let (dq, dr) = [(1, 0), (0, 1), (-1, 1), (-1, 0), (0, -1), (1, -1)][side];
                let (sq, sr) = [(0, -1), (1, -1), (1, 0), (0, 1), (-1, 1), (-1, 0)][side];
                centres.push((sq * ring + dq * step, sr * ring + dr * step));
            }
        }
        ring += 1;
    }
    centres.truncate(count);
    let span = centres
        .iter()
        .map(|&(q, r)| hex(q, r).length())
        .fold(0., f32::max);
    let spacing = 1.;
    let footprint = (span + 0.5) * 2. * spacing;
    let scale = Vec3::new(size.x / footprint, 1., size.z / footprint);
    let radius = 0.5 * spacing / (std::f32::consts::PI / p.sides as f32).cos();
    let mut builder = Builder::default();
    for &(q, r) in &centres {
        let c = hex(q, r) * spacing;
        let height = size.y * (0.45 + 0.55 * random.unit());
        let tilt = random.direction() * p.fracture_depth;
        let tilt = Vec3::new(tilt.x, 0., tilt.z);
        let ring_points: Vec<Vec3> = (0..p.sides)
            .map(|k| {
                let a = (k as f32 + 0.5 * random.signed() * p.noise.min(0.3) * 4.)
                    * std::f32::consts::TAU
                    / p.sides as f32
                    + std::f32::consts::FRAC_PI_6;
                let rr = radius * (0.9 + 0.1 * random.unit()) * (1. - p.erosion * 0.15);
                Vec3::new(c.x + a.cos() * rr, 0., c.y + a.sin() * rr)
            })
            .collect();
        let top: Vec<Vec3> = ring_points
            .iter()
            .map(|v| {
                let offset = (*v - Vec3::new(c.x, 0., c.y)).dot(tilt);
                Vec3::new(v.x, height + offset * radius, v.z)
            })
            .collect();
        let bottom: Vec<Vec3> = ring_points
            .iter()
            .map(|v| Vec3::new(v.x, 0., v.z))
            .collect();
        let part = builder.prism(&bottom, &top, None, scale);
        builder.parts.push(part);
    }
    builder.finish()
}

/// Crystals: prisms with pyramidal tips radiating from a common base.
fn crystals(p: &Params, random: &mut Random) -> Rock {
    let size = Vec3::from(p.size);
    let mut builder = Builder::default();
    for k in 0..p.parts {
        let lead = k == 0;
        let length = size.y * if lead { 1. } else { 0.4 + 0.5 * random.unit() };
        let width = size.x.min(size.z) * 0.25 * if lead { 1. } else { 0.5 + 0.5 * random.unit() };
        let axis = if lead {
            Vec3::Y
        } else {
            let d = random.direction();
            Vec3::new(d.x, d.y.abs() + 0.6, d.z).normalize()
        };
        let base = if lead {
            Vec3::ZERO
        } else {
            Vec3::new(random.signed(), 0., random.signed()) * size.x.min(size.z) * 0.2
        };
        let rotation = Quat::from_rotation_arc(Vec3::Y, axis);
        let spin = random.unit() * std::f32::consts::TAU;
        let body = length * 0.75;
        let ring = |h: f32, r: f32| -> Vec<Vec3> {
            (0..p.sides)
                .map(|s| {
                    let a = spin + s as f32 * std::f32::consts::TAU / p.sides as f32;
                    base + rotation * Vec3::new(a.cos() * r, h, a.sin() * r)
                })
                .collect()
        };
        let bottom = ring(-width * 0.5, width * 0.85);
        let top = ring(body, width);
        let tip = base + rotation * Vec3::new(0., length, 0.);
        let part = builder.prism(&bottom, &top, Some(tip), Vec3::ONE);
        builder.parts.push(part);
    }
    builder.finish()
}

fn hex(q: i32, r: i32) -> glam::Vec2 {
    glam::Vec2::new(q as f32 + r as f32 * 0.5, r as f32 * 3f32.sqrt() * 0.5)
}

#[derive(Default)]
struct Builder {
    positions: Vec<[f32; 3]>,
    triangles: Vec<[u32; 3]>,
    parts: Vec<Vec<[f32; 3]>>,
}
impl Builder {
    /// Closed prism from two rings (same count, counter-clockwise from above),
    /// optionally capped by a tip instead of a flat top. Returns its points.
    fn prism(
        &mut self,
        bottom: &[Vec3],
        top: &[Vec3],
        tip: Option<Vec3>,
        scale: Vec3,
    ) -> Vec<[f32; 3]> {
        let n = bottom.len() as u32;
        let start = self.positions.len() as u32;
        let mut points = Vec::new();
        for v in bottom.iter().chain(top) {
            let v = (*v * scale).to_array();
            self.positions.push(v);
            points.push(v);
        }
        let b = |k: u32| start + k % n;
        let t = |k: u32| start + n + k % n;
        for k in 0..n {
            self.triangles.push([b(k), t(k + 1), b(k + 1)]);
            self.triangles.push([b(k), t(k), t(k + 1)]);
        }
        // Bottom cap.
        for k in 1..n - 1 {
            self.triangles.push([b(0), b(k), b(k + 1)]);
        }
        match tip {
            Some(tip) => {
                let apex = self.positions.len() as u32;
                let v = (tip * scale).to_array();
                self.positions.push(v);
                points.push(v);
                for k in 0..n {
                    self.triangles.push([t(k), apex, t(k + 1)]);
                }
            }
            None => {
                for k in 1..n - 1 {
                    self.triangles.push([t(0), t(k + 1), t(k)]);
                }
            }
        }
        points
    }
    fn finish(self) -> Rock {
        Rock {
            geometry: Geometry {
                positions: self.positions,
                triangles: self.triangles,
                material_coordinates: None,
                material_edge: None,
            },
            parts: self.parts,
        }
    }
}

/// Unit icosphere: shared vertices, outward counter-clockwise triangles.
pub(crate) fn icosphere(detail: u8) -> (Vec<Vec3>, Vec<[u32; 3]>) {
    let t = (1. + 5f32.sqrt()) / 2.;
    let mut vertices: Vec<Vec3> = [
        [-1., t, 0.],
        [1., t, 0.],
        [-1., -t, 0.],
        [1., -t, 0.],
        [0., -1., t],
        [0., 1., t],
        [0., -1., -t],
        [0., 1., -t],
        [t, 0., -1.],
        [t, 0., 1.],
        [-t, 0., -1.],
        [-t, 0., 1.],
    ]
    .iter()
    .map(|v| Vec3::from(*v).normalize())
    .collect();
    let mut triangles: Vec<[u32; 3]> = vec![
        [0, 11, 5],
        [0, 5, 1],
        [0, 1, 7],
        [0, 7, 10],
        [0, 10, 11],
        [1, 5, 9],
        [5, 11, 4],
        [11, 10, 2],
        [10, 7, 6],
        [7, 1, 8],
        [3, 9, 4],
        [3, 4, 2],
        [3, 2, 6],
        [3, 6, 8],
        [3, 8, 9],
        [4, 9, 5],
        [2, 4, 11],
        [6, 2, 10],
        [8, 6, 7],
        [9, 8, 1],
    ];
    for _ in 0..detail {
        let mut midpoints: HashMap<(u32, u32), u32> = HashMap::new();
        let mut middle = |a: u32, b: u32, vertices: &mut Vec<Vec3>| -> u32 {
            let key = (a.min(b), a.max(b));
            *midpoints.entry(key).or_insert_with(|| {
                vertices.push(((vertices[a as usize] + vertices[b as usize]) * 0.5).normalize());
                vertices.len() as u32 - 1
            })
        };
        let mut next = Vec::with_capacity(triangles.len() * 4);
        for [a, b, c] in triangles {
            let ab = middle(a, b, &mut vertices);
            let bc = middle(b, c, &mut vertices);
            let ca = middle(c, a, &mut vertices);
            next.extend([[a, ab, ca], [b, bc, ab], [c, ca, bc], [ab, bc, ca]]);
        }
        triangles = next;
    }
    (vertices, triangles)
}

fn adjacency(count: usize, triangles: &[[u32; 3]]) -> Vec<Vec<u32>> {
    let mut out = vec![Vec::new(); count];
    for t in triangles {
        for k in 0..3 {
            let (a, b) = (t[k], t[(k + 1) % 3]);
            if !out[a as usize].contains(&b) {
                out[a as usize].push(b);
            }
            if !out[b as usize].contains(&a) {
                out[b as usize].push(a);
            }
        }
    }
    out
}

pub(crate) fn hash(x: i32, y: i32, z: i32, seed: u64) -> f32 {
    let mut h = seed
        ^ (x as u64).wrapping_mul(0x9e37_79b9_7f4a_7c15)
        ^ (y as u64).wrapping_mul(0xc2b2_ae3d_27d4_eb4f)
        ^ (z as u64).wrapping_mul(0x1656_67b1_9e37_79f9);
    h ^= h >> 33;
    h = h.wrapping_mul(0xff51_afd7_ed55_8ccd);
    h ^= h >> 33;
    (h >> 40) as f32 / (1u64 << 24) as f32 * 2. - 1.
}

/// Smooth value noise in [-1, 1].
pub(crate) fn value_noise(p: Vec3, seed: u64) -> f32 {
    let i = p.floor();
    let f = p - i;
    let s = f * f * (Vec3::splat(3.) - 2. * f);
    let (x, y, z) = (i.x as i32, i.y as i32, i.z as i32);
    let lerp = |a: f32, b: f32, t: f32| a + (b - a) * t;
    let c = |dx, dy, dz| hash(x + dx, y + dy, z + dz, seed);
    lerp(
        lerp(
            lerp(c(0, 0, 0), c(1, 0, 0), s.x),
            lerp(c(0, 1, 0), c(1, 1, 0), s.x),
            s.y,
        ),
        lerp(
            lerp(c(0, 0, 1), c(1, 0, 1), s.x),
            lerp(c(0, 1, 1), c(1, 1, 1), s.x),
            s.y,
        ),
        s.z,
    )
}

pub(crate) fn fbm(p: Vec3, seed: u64, octaves: u32) -> f32 {
    let (mut sum, mut amplitude, mut frequency, mut norm) = (0., 1., 1., 0.);
    for o in 0..octaves {
        sum += value_noise(p * frequency, seed.wrapping_add(o as u64)) * amplitude;
        norm += amplitude;
        amplitude *= 0.5;
        frequency *= 2.03;
    }
    sum / norm
}

/// xorshift64.
struct Random(u64);
impl Random {
    fn new(seed: u64) -> Self {
        Self(seed.max(1) ^ 0x6a09_e667_f3bc_c909)
    }
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn unit(&mut self) -> f32 {
        (self.next() >> 40) as f32 / (1u64 << 24) as f32
    }
    fn signed(&mut self) -> f32 {
        self.unit() * 2. - 1.
    }
    fn direction(&mut self) -> Vec3 {
        loop {
            let v = Vec3::new(self.signed(), self.signed(), self.signed());
            let l = v.length_squared();
            if l > 1e-4 && l <= 1. {
                return v / l.sqrt();
            }
        }
    }
}

/// Engine command operations.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
pub enum Operation {
    /// Generate without changing the scene: resolved parameters and mesh stats.
    Generate { recipe: Recipe },
    /// Place a fixed rock in the scene as a mesh asset and instance (paused scene).
    Place {
        /// Instance ID; the asset is `rock-<id>`.
        id: String,
        recipe: Recipe,
        position: [f32; 3],
        /// Yaw in degrees around +Y.
        #[serde(default)]
        yaw_degrees: f32,
        #[serde(default = "one")]
        scale: f32,
        #[serde(default = "rock_color")]
        color: [f32; 3],
        /// Static collision against the mesh.
        #[serde(default = "yes")]
        collision: bool,
        /// Optional surface material (see `materials`).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        material: Option<Box<crate::materials::Material>>,
    },
    /// Cover the scene's fixed surfaces (terrain, landforms, fixed bodies)
    /// with rocks by rules (paused scene). Replaces this scatter's earlier output.
    Scatter { scatter: Box<Scatter> },
    /// Build a rock massif: a mountain made of rock (form, strata, joints,
    /// weathering) as fixed mesh tiles with collision (paused scene).
    /// Replaces this massif's earlier output.
    Massif { massif: Box<crate::massif::Massif> },
    /// Remove a massif's output.
    RemoveMassif { id: String },
    /// Break rock out of a massif (paused scene): the region is cut from its
    /// recipe and rebuilt, and the rock that filled it becomes loose granular
    /// stones that fall when the simulation runs.
    BreakMassif {
        #[serde(rename = "break")]
        request: Box<crate::massif::Break>,
    },
}

pub const MAX_RULES: usize = 16;
pub const MAX_SCATTER_CANDIDATES: usize = 20_000;
pub const MAX_FIXED_ROCKS: usize = 4_000;

/// Rule-based placement over the scene's fixed surfaces, seen from above.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Scatter {
    /// Names the output: instances `<id>-<rule>-<n>`, assets
    /// `rock-<id>-<rule>-<variant>`, granular placements in group `<id>`.
    pub id: String,
    /// Area in x/z (metres).
    pub min: [f32; 2],
    pub max: [f32; 2],
    /// Rays go down from `top` to `bottom` (metres).
    pub top: f32,
    pub bottom: f32,
    #[serde(default)]
    pub seed: u64,
    pub rules: Vec<Rule>,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Rule {
    pub id: String,
    /// Candidates per square metre over the whole area (before the filters
    /// below); `clustering` gathers them into patches without changing the total.
    pub density: f32,
    /// Surface slope range in degrees (0 flat, 90 vertical).
    #[serde(default = "any_slope")]
    pub slope_degrees: [f32; 2],
    /// Surface height range in metres.
    #[serde(default = "any_height")]
    pub height: [f32; 2],
    /// Radius (metres) of the surroundings `rise` and `drop` look at; 0
    /// ignores them. The surface is probed in eight directions at this
    /// distance.
    #[serde(default)]
    pub context_radius: f32,
    /// How far the highest nearby surface stands above this point (metres):
    /// a high minimum keeps the foot of walls and cliffs.
    #[serde(default = "any_relief")]
    pub rise: [f32; 2],
    /// How far the lowest nearby surface lies below this point (metres;
    /// open air counts as a drop to `bottom`): a high minimum keeps ledges
    /// and cliff edges.
    #[serde(default = "any_relief")]
    pub drop: [f32; 2],
    /// Clumping: 0 uniform .. 1 tight patches of `cluster_size` metres.
    #[serde(default)]
    pub clustering: f32,
    #[serde(default = "cluster_size")]
    pub cluster_size: f32,
    /// Random uniform scale range.
    #[serde(default = "unit_range")]
    pub scale: [f32; 2],
    /// Fraction of a rock's height buried in the surface (0..0.9).
    #[serde(default)]
    pub sink: f32,
    /// 0 keeps rocks upright .. 1 aligns them to the surface.
    #[serde(default)]
    pub align: f32,
    pub output: Output,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Output {
    /// Fixed scenery: mesh instances sharing `variants` generated assets.
    Fixed {
        recipe: Recipe,
        #[serde(default = "one_variant")]
        variants: u8,
        #[serde(default = "rock_color")]
        color: [f32; 3],
        /// Per-rock brightness variation (0..0.5).
        #[serde(default)]
        color_jitter: f32,
        #[serde(default = "yes")]
        collision: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        material: Option<Box<crate::materials::Material>>,
    },
    /// Granular stones of an existing template, fixed (`anchored`) until
    /// disturbed or loose from the start.
    Stones {
        template: String,
        materials: Vec<crate::granular::document::Weighted>,
        #[serde(default)]
        anchored: bool,
    },
}
fn any_slope() -> [f32; 2] {
    [0., 90.]
}
fn any_relief() -> [f32; 2] {
    [-200_000., 200_000.]
}
fn any_height() -> [f32; 2] {
    [-100_000., 100_000.]
}
fn cluster_size() -> f32 {
    6.
}
fn unit_range() -> [f32; 2] {
    [1., 1.]
}
fn one_variant() -> u8 {
    1
}

impl Scatter {
    pub fn validate(&self) -> Result<()> {
        let finite = |v: &[f32]| v.iter().all(|x| x.is_finite() && x.abs() <= 100_000.);
        let area = (self.max[0] - self.min[0]) * (self.max[1] - self.min[1]);
        if self.id.is_empty()
            || self.id.len() > 32
            || !self
                .id
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
            || !finite(&self.min)
            || !finite(&self.max)
            || self.min[0] >= self.max[0]
            || self.min[1] >= self.max[1]
            || self.max[0] - self.min[0] > 4000.
            || self.max[1] - self.min[1] > 4000.
            || !finite(&[self.top, self.bottom])
            || self.bottom >= self.top
            || self.rules.is_empty()
            || self.rules.len() > MAX_RULES
        {
            return Err(invalid(
                "Scatter: id of 1..32 letters/digits/_/-, area min<max up to 4 km a side, bottom<top, 1..16 rules",
            ));
        }
        let mut candidates = 0.;
        let mut ids = std::collections::BTreeSet::new();
        for r in &self.rules {
            let range = |v: [f32; 2], lo: f32, hi: f32| {
                v[0].is_finite() && v[1].is_finite() && lo <= v[0] && v[0] <= v[1] && v[1] <= hi
            };
            if r.id.is_empty()
                || r.id.len() > 16
                || !r.id.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
                || !ids.insert(r.id.as_str())
                || !r.density.is_finite()
                || !(0. ..=100.).contains(&r.density)
                || !range(r.slope_degrees, 0., 90.)
                || !range(r.height, -100_000., 100_000.)
                || !(0. ..=100.).contains(&r.context_radius)
                || !range(r.rise, -200_000., 200_000.)
                || !range(r.drop, -200_000., 200_000.)
                || !(0. ..=1.).contains(&r.clustering)
                || !(0.1..=1000.).contains(&r.cluster_size)
                || !range(r.scale, 0.01, 100.)
                || !(0. ..=0.9).contains(&r.sink)
                || !(0. ..=1.).contains(&r.align)
            {
                return Err(invalid(format!(
                    "Scatter rule {}: unique id of 1..16 letters/digits/_, density 0..100 per m², slope 0..90, context_radius 0..100, height/rise/drop and scale ranges low<=high (scale 0.01..100), clustering 0..1, cluster_size 0.1..1000, sink 0..0.9, align 0..1",
                    r.id
                )));
            }
            if let Output::Fixed {
                recipe,
                variants,
                color,
                color_jitter,
                ..
            } = &r.output
            {
                recipe.validate()?;
                if !(1..=16).contains(variants)
                    || !color.iter().all(|c| (0. ..=1.).contains(c))
                    || !(0. ..=0.5).contains(color_jitter)
                {
                    return Err(invalid(format!(
                        "Scatter rule {}: variants 1..16, color 0..1, color_jitter 0..0.5",
                        r.id
                    )));
                }
            }
            candidates += r.density * area;
        }
        if candidates > MAX_SCATTER_CANDIDATES as f32 {
            return Err(invalid(format!(
                "Scatter: {candidates:.0} candidates exceed {MAX_SCATTER_CANDIDATES}; lower densities or the area"
            )));
        }
        Ok(())
    }

    /// Candidate (x, z) points of a rule: seeded uniform samples thinned by a
    /// clumping mask.
    pub fn candidates(&self, rule: usize) -> Vec<[f32; 2]> {
        let r = &self.rules[rule];
        let area = (self.max[0] - self.min[0]) * (self.max[1] - self.min[1]);
        let count = (r.density * area).round() as usize;
        let mut random =
            Random::new(self.seed ^ (rule as u64 + 1).wrapping_mul(0x2545_f491_4f6c_dd1d));
        let mask_seed = random.next();
        let mut out = Vec::with_capacity(count);
        // Clustering redistributes the same number of points into patches:
        // draw until `count` are kept (bounded, so a sparse mask cannot spin).
        let mut attempts = count.saturating_mul(64);
        while out.len() < count && attempts > 0 {
            attempts -= 1;
            let x = self.min[0] + random.unit() * (self.max[0] - self.min[0]);
            let z = self.min[1] + random.unit() * (self.max[1] - self.min[1]);
            if r.clustering > 0. {
                let n = fbm(Vec3::new(x, 0., z) / r.cluster_size, mask_seed, 3) * 0.5 + 0.5;
                let keep = ((n - r.clustering * 0.5) / (1. - r.clustering * 0.5)).clamp(0., 1.);
                if random.unit() > keep.powf(1. + 3. * r.clustering) {
                    continue;
                }
            }
            out.push([x, z]);
        }
        out
    }

    /// Per-candidate random values (yaw, scale, tilt, variant, colour), seeded.
    pub fn randoms(&self, rule: usize) -> impl FnMut() -> [f32; 5] {
        let mut random =
            Random::new(self.seed ^ (rule as u64 + 1).wrapping_mul(0x9e37_79b9_7f4a_7c15) ^ 0xabcd);
        move || {
            [
                random.unit(),
                random.unit(),
                random.unit(),
                random.unit(),
                random.unit(),
            ]
        }
    }
}
fn one() -> f32 {
    1.
}
fn yes() -> bool {
    true
}
fn rock_color() -> [f32; 3] {
    [0.45, 0.43, 0.4]
}

pub fn summary(recipe: &Recipe, rock: &Rock) -> serde_json::Value {
    serde_json::json!({
        "params": recipe.resolve(),
        "vertices": rock.geometry.positions.len(),
        "triangles": rock.geometry.triangles.len(),
        "extents_m": rock.extents(),
        "parts": rock.parts.len(),
        "smooth": recipe.smooth(),
    })
}
