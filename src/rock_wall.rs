//! Experimental seeded planar rock field, extracted natively by Dual Contouring.
//! Local authoring tool, not a replacement for terrain/planet streaming.
use crate::model::{Result, invalid};
use glam::DVec3;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::sync::Arc;
pub(crate) mod dual;
mod edge_wear;
mod planar;
pub use edge_wear::EdgeWear;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Pattern {
    pub coverage: f64,
    pub density: f64,
    pub scale: f64,
    pub intensity: f64,
}
impl Pattern {
    pub fn validate(&self) -> Result<()> {
        if !self.coverage.is_finite()
            || !(0. ..=1.).contains(&self.coverage)
            || !self.density.is_finite()
            || !(0. ..=8.).contains(&self.density)
            || !self.scale.is_finite()
            || !(0.1..=10.).contains(&self.scale)
            || !self.intensity.is_finite()
            || !(0. ..=2.).contains(&self.intensity)
        {
            return Err(invalid(
                "Rock pattern: coverage0..1, density0..8, scale0.1..10, intensity0..2",
            ));
        }
        Ok(())
    }
}
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum Extraction {
    #[default]
    DualContouring,
    PlanarUnion,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Settings {
    pub seed: u64,
    pub width_meters: f64,
    pub height_meters: f64,
    pub depth_meters: f64,
    pub layer_meters: f64,
    pub block_meters: f64,
    pub relief_meters: f64,
    pub bedding_slope: f64,
    pub joint_shear: f64,
    pub bevel_meters: f64,
    pub spacing_meters: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pattern: Option<Pattern>,
    #[serde(default)]
    pub extraction: Extraction,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub edge_wear: Option<EdgeWear>,
    /// Keep every fracture slab in front of the support core as block size changes.
    /// Requires full pattern coverage. Legacy placement is retained when false.
    #[serde(default)]
    pub continuous_cover: bool,
}
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Publication {
    pub settings: Settings,
    pub asset: String,
    pub instance: String,
    pub position: [f32; 3],
    pub color: [f32; 3],
    #[serde(default)]
    pub material: crate::materials::Material,
    #[serde(default)]
    pub collision: Option<bool>,
}
fn hash(mut s: u64) -> f64 {
    s = s.wrapping_add(0x9e3779b97f4a7c15);
    s = (s ^ (s >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
    s = (s ^ (s >> 27)).wrapping_mul(0x94d049bb133111eb);
    ((s ^ (s >> 31)) >> 11) as f64 / (1u64 << 53) as f64
}
#[derive(Clone)]
struct Convex {
    planes: Vec<(DVec3, f64)>,
}
impl Convex {
    // A min-of-planes cannot beat the union once any plane is below it.
    fn above(&self, p: DVec3, threshold: f64) -> Option<(f64, DVec3)> {
        let mut best = (f64::INFINITY, DVec3::Y);
        for &(n, d) in &self.planes {
            let v = d - n.dot(p);
            if v <= threshold {
                return None;
            }
            if v < best.0 {
                best = (v, n);
            }
        }
        Some(best)
    }
    fn value(&self, p: DVec3) -> (f64, DVec3) {
        let mut best = (f64::INFINITY, DVec3::Y);
        for &(n, d) in &self.planes {
            let v = d - n.dot(p);
            if v < best.0 {
                best = (v, n);
            }
        }
        best
    }
}
fn box_planes(lo: DVec3, hi: DVec3) -> Vec<(DVec3, f64)> {
    vec![
        (DVec3::X, hi.x),
        (-DVec3::X, -lo.x),
        (DVec3::Y, hi.y),
        (-DVec3::Y, -lo.y),
        (DVec3::Z, hi.z),
        (-DVec3::Z, -lo.z),
    ]
}
impl Settings {
    pub fn validate(&self) -> Result<()> {
        if let Some(p) = &self.pattern {
            p.validate()?;
        }
        if let Some(wear) = &self.edge_wear {
            wear.validate()?;
            if wear.active() && self.extraction == Extraction::PlanarUnion {
                return Err(invalid(
                    "Spatially varying edge wear requires dual_contouring; planar_union supports constant planar cuts only",
                ));
            }
        }
        if self.continuous_cover && self.pattern.as_ref().is_some_and(|p| p.coverage != 1.) {
            return Err(invalid(
                "continuous_cover requires pattern.coverage=1; use block/layer size to reduce block count",
            ));
        }
        let length = |v: f64| v.is_finite() && (0.05..=1000.).contains(&v);
        if ![
            self.width_meters,
            self.height_meters,
            self.depth_meters,
            self.layer_meters,
            self.block_meters,
            self.relief_meters,
        ]
        .into_iter()
        .all(length)
            || !self.spacing_meters.is_finite()
            || !(0.02..=2.).contains(&self.spacing_meters)
            || !self.bedding_slope.is_finite()
            || self.bedding_slope.abs() > 0.75
            || !self.joint_shear.is_finite()
            || self.joint_shear.abs() > 0.75
            || !self.bevel_meters.is_finite()
            || !(0.001..=self.layer_meters.min(self.block_meters) * 0.4)
                .contains(&self.bevel_meters)
            || self.relief_meters > self.depth_meters * 2.
        {
            return Err(invalid(
                "Rock experiment requires finite metric dimensions, bevel below40% layer/block, relief<=2depth, spacing0.02..2 and slopes<=0.75",
            ));
        }
        let work = (self.height_meters + self.width_meters * self.bedding_slope.abs())
            / self.layer_meters
            * (self.width_meters + self.height_meters * self.joint_shear.abs())
            / self.block_meters;
        if work > 256. {
            return Err(invalid(
                "Rock experiment exceeds256 approximate fracture cells; split authoring region",
            ));
        }
        Ok(())
    }
}

pub(crate) struct Prepared {
    blocks: Vec<Convex>,
    core: Convex,
    clip: Convex,
    settings: Settings,
}
impl Prepared {
    pub(crate) fn sample(&self, p: DVec3) -> (f64, DVec3) {
        self.sample_kind(p, true)
    }
    /// Same fracture planes/wear, without the isolated specimen's side/back caps.
    pub(crate) fn sample_front(&self, p: DVec3) -> (f64, DVec3) {
        self.sample_kind(p, false)
    }
    fn sample_kind(&self, p: DVec3, closed: bool) -> (f64, DVec3) {
        let mut value = if closed {
            self.core.value(p)
        } else {
            let (n, d) = self.core.planes[5];
            (d - n.dot(p), n)
        };
        for (index, block) in self.blocks.iter().enumerate() {
            if let Some(mut candidate) = block.above(p, value.0) {
                if let Some(wear) = self.settings.edge_wear.as_ref().filter(|w| w.active()) {
                    candidate.0 = wear.cut(p, index as u64, &block.planes, candidate.0);
                }
                if candidate.0 > value.0 {
                    value = candidate;
                }
            }
        }
        if closed {
            let bound = self.clip.value(p);
            if bound.0 < value.0 { bound } else { value }
        } else {
            value
        }
    }
}
pub(crate) fn prepare(s: &Settings) -> Result<Prepared> {
    s.validate()?;
    let original = s;
    let mut effective = s.clone();
    let coverage = if let Some(p) = &s.pattern {
        effective.layer_meters *= p.scale;
        effective.block_meters *= p.scale;
        effective.relief_meters *= p.intensity;
        effective.bevel_meters *= p.scale;
        if p.intensity == 0. { 0. } else { p.coverage }
    } else {
        1.
    };
    let tilt_gain = original.pattern.as_ref().map_or(1., |p| p.intensity);
    let secondary_planes = original
        .pattern
        .as_ref()
        .map_or(2, |p| (2. * p.density).round() as u64);
    let s = &effective;
    let w = s.width_meters;
    let h = s.height_meters;
    let depth = s.depth_meters;
    // Bedding/joint coordinates share geological direction, with correlated local
    // planes rather than independent per-vertex noise. Transform plane normals
    // back to world space, preserving exact planar Hermite normals.
    let normal = |n: DVec3| DVec3::new(n.x - s.bedding_slope * n.y, n.y - s.joint_shear * n.x, n.z);
    let mut blocks = vec![];
    let y_min = -s.bedding_slope.abs() * w * 0.5 - s.layer_meters;
    let y_max = h + s.bedding_slope.abs() * w * 0.5 + s.layer_meters;
    let x_span = w * 0.5 + h * s.joint_shear.abs() + s.block_meters * 2.;
    let mut y = y_min;
    let mut row = 0u64;
    let mut candidates = 0usize;
    while y < y_max && coverage > 0. {
        let r = hash(s.seed ^ row.wrapping_mul(1009));
        let layer = s.layer_meters * (0.65 + 0.7 * r);
        let mut x = -x_span - s.block_meters * hash(s.seed ^ row.wrapping_mul(37));
        let mut col = 0u64;
        while x < x_span {
            candidates += 1;
            if candidates > 2048 {
                return Err(invalid(
                    "Rock pattern preparation exceeds2048 fracture candidates",
                ));
            }
            let seed = s.seed ^ row.wrapping_mul(0x9e3779b9) ^ col.wrapping_mul(0x85ebca6b);
            let a = hash(seed);
            let b = hash(seed.wrapping_add(1));
            let c = hash(seed.wrapping_add(2));
            let width = s.block_meters * (0.55 + 0.95 * a);
            let front = -s.relief_meters * (0.15 + 0.85 * b);
            let tilt_x = (c - 0.5) * 0.9 * tilt_gain;
            let tilt_y = (0.18 + (a - 0.5) * 0.8) * tilt_gain;
            let bottom = y + layer * (b - 0.5) * 0.8;
            let top = y + layer * (1.12 + 0.4 * c);
            let (bottom, top) = if s.continuous_cover {
                (bottom.min(y - 0.15 * layer), top.max(y + 1.2 * layer))
            } else {
                (bottom, top)
            };
            let mid = (bottom + top) * 0.5;
            let mut planes = box_planes(
                DVec3::new(x, bottom, -depth * 4.),
                DVec3::new(x + width, top, depth),
            );
            // The front fracture face is oblique, not an extruded vertical prism.
            planes.push((
                DVec3::new(tilt_x, tilt_y, -1.),
                -front + tilt_x * (x + width * 0.5) + tilt_y * mid,
            ));
            // Secondary fractures truncate a portion of each exposed slab. Their
            // intersections make irregular polygonal faces, not rectangular tiles.
            for j in 0..secondary_planes {
                let u = hash(seed.wrapping_add(100 + j * 3));
                let v = hash(seed.wrapping_add(101 + j * 3));
                let nx = (u - 0.5) * 1.5 * tilt_gain;
                let ny = (v - 0.5) * 1.3 * tilt_gain;
                planes.push((
                    DVec3::new(nx, ny, -1.),
                    -front
                        + nx * (x + width * 0.5)
                        + ny * mid
                        + s.relief_meters * (0.05 + 0.18 * v),
                ));
            }
            // Irregular chipped margins: bevels cut planes where front meets
            // cross joints and bedding. Different widths retain larger flat faces.
            for (nx, ny) in [(1., 0.), (-1., 0.), (0., 1.), (0., -1.)]
                .into_iter()
                .filter(|_| !s.continuous_cover)
            {
                let u = hash(seed.wrapping_add((nx + 2. * ny + 8.) as u64));
                let cut = s.bevel_meters * (0.35 + 1.3 * u);
                let boundary = if nx > 0. {
                    x + width
                } else if nx < 0. {
                    -x
                } else if ny > 0. {
                    top
                } else {
                    -bottom
                };
                let weight = 0.5 + u;
                planes.push((DVec3::new(nx, ny, -weight), boundary - weight * front - cut));
            }
            if s.continuous_cover {
                // Lateral block size must not amplify tilt until the front plane
                // retreats behind the core. Bound front excursion in relief units
                // over the entire slab, before the shared geological transform.
                // Only fracture planes (not the box/support bounds) are adjusted.
                for (index, (n, d)) in planes.iter_mut().enumerate().skip(6) {
                    let span = n.x.abs() * width * 0.5 + n.y.abs() * (top - bottom) * 0.5;
                    let gain = if span > 0. {
                        (0.35 * s.relief_meters / span).min(1.)
                    } else {
                        1.
                    };
                    n.x *= gain;
                    n.y *= gain;
                    let projection = s.relief_meters * (0.65 + 0.1 * hash(seed ^ index as u64));
                    *d = n.x * (x + width * 0.5) + n.y * mid + projection;
                }
            }
            // Convert local q=(x-shear*y,y-bedding*x,z) planes to world.
            for (n, d) in &mut planes {
                let world = normal(*n);
                let len = world.length();
                *n = world / len;
                *d /= len;
            }
            if hash(seed.wrapping_add(991)) < coverage {
                blocks.push(Convex { planes });
            }
            x += width * (0.86 + 0.08 * c);
            col += 1;
            if blocks.len() > 512 || col > 512 {
                return Err(invalid("Rock fracture cell budget exceeded512"));
            }
        }
        y += layer;
        row += 1;
        if row > 512 {
            return Err(invalid("Rock pattern exceeds layer work budget"));
        }
    }
    let core = Convex {
        planes: box_planes(
            DVec3::new(-w * 0.5, 0., 0.15),
            DVec3::new(w * 0.5, h, depth),
        ),
    };
    let clip = Convex {
        planes: box_planes(
            DVec3::new(-w * 0.5, 0., -depth * 5.),
            DVec3::new(w * 0.5, h, depth),
        ),
    };
    Ok(Prepared {
        blocks,
        core,
        clip,
        settings: effective,
    })
}

pub fn compile(original: &Settings) -> Result<(Arc<crate::meshes::Geometry>, serde_json::Value)> {
    let prepared = prepare(original)?;
    let s = &prepared.settings;
    let (w, h, depth) = (s.width_meters, s.height_meters, s.depth_meters);
    let wear = original.edge_wear.as_ref().filter(|w| w.active());
    let field = |p: DVec3| prepared.sample(p);
    // Include a full exterior collar. All six domain faces must remain empty.
    let pad = s.spacing_meters * 2.137;
    let lo = DVec3::new(
        -w * 0.5 - pad,
        -pad,
        -s.relief_meters - s.block_meters - s.layer_meters - pad,
    );
    let hi = DVec3::new(w * 0.5 + pad, h + pad, depth + pad);
    let cells = (hi - lo)
        .to_array()
        .map(|v| (v / s.spacing_meters).ceil() as usize);
    let started = std::time::Instant::now();
    let (geometry, mut report) = match s.extraction {
        Extraction::DualContouring => {
            if wear.is_some() {
                let eps = s.spacing_meters / 128.;
                dual::extract_density(
                    |p| field(p).0,
                    |p| {
                        DVec3::new(
                            field(p - DVec3::X * eps).0 - field(p + DVec3::X * eps).0,
                            field(p - DVec3::Y * eps).0 - field(p + DVec3::Y * eps).0,
                            field(p - DVec3::Z * eps).0 - field(p + DVec3::Z * eps).0,
                        )
                        .try_normalize()
                        .unwrap_or(DVec3::Y)
                    },
                    lo,
                    cells,
                    s.spacing_meters,
                    None,
                )?
            } else {
                dual::extract(field, lo, cells, s.spacing_meters)?
            }
        }
        Extraction::PlanarUnion => {
            let geometry = planar::extract(&prepared.blocks, &prepared.core, &prepared.clip)?;
            let report = serde_json::json!({"extraction":"planar_boolean_union","vertices":geometry.positions.len(),"triangles":geometry.triangles.len(),"voxel_junctions":false,"manifold_guarantee":false});
            (geometry, report)
        }
    };
    report["edge_wear"] = serde_json::json!({"settings":original.edge_wear,"subtractive":true,"resolution_warning":wear.is_some_and(|w| w.width_meters < 2.*s.spacing_meters || (w.chip_frequency>0. && w.chip_size_meters < 2.*s.spacing_meters)),"concave_junction_repair":false});
    report["generation_seconds"] = serde_json::json!(started.elapsed().as_secs_f64());
    report["fracture_cells"] = serde_json::json!(prepared.blocks.len());
    report["settings"] = serde_json::to_value(original).map_err(|e| invalid(e.to_string()))?;
    report["continuous_cover"] = serde_json::json!(original.continuous_cover);
    report["model"] = serde_json::json!("union_of_oblique_bevelled_strata_with_connected_core");
    report["streaming"] = serde_json::json!(false);
    Ok((Arc::new(geometry), report))
}

pub fn publication(
    p: Publication,
) -> Result<(
    crate::meshes::Asset,
    crate::meshes::Instance,
    serde_json::Value,
)> {
    let (geometry, report) = compile(&p.settings)?;
    let asset = crate::meshes::Asset {
        id: p.asset.clone(),
        geometry,
        shading: crate::meshes::Shading::Flat,
        material: p.material,
        rig: None,
        clips: vec![],
    };
    let instance = crate::meshes::Instance {
        id: p.instance,
        asset: p.asset,
        position: p.position,
        rotation: [0., 0., 0., 1.],
        scale: 1.,
        color: p.color,
        playback: None,
        attachment: None,
    };
    Ok((asset, instance, report))
}

/// Local overlapping fracture plates on a supporting signed field. Positive is
/// solid. No allocations or independent render meshes; caller owns the base field.
pub(crate) fn plates_density(
    point: DVec3,
    seed: u64,
    layer: f64,
    block: f64,
    relief: f64,
    density: f64,
    wear: Option<&EdgeWear>,
) -> f64 {
    let [u, v, distance] = point.to_array();
    let ix = (u / block).floor() as i64;
    let iy = (v / layer).floor() as i64;
    let mut solid = distance - 0.35 * relief;
    for dy in -1i64..=1 {
        for dx in -1i64..=1 {
            let x = ix.wrapping_add(dx);
            let y = iy.wrapping_add(dy);
            let seed = seed
                ^ (x as u64).wrapping_mul(0x517cc1b727220a95)
                ^ (y as u64).wrapping_mul(0x85ebca6b);
            let a = hash(seed);
            let b = hash(seed.wrapping_add(1));
            let c = hash(seed.wrapping_add(2));
            let cx = (x as f64 + 0.5 + (a - 0.5) * 0.4) * block;
            let cy = (y as f64 + 0.5 + (b - 0.5) * 0.4) * layer;
            let hu = block * (0.55 + 0.4 * b);
            let hv = layer * (0.5 + 0.2 * c);
            let du = u - cx;
            let dv = v - cy;
            let front = distance
                + relief
                    * (0.25
                        + 0.75 * a
                        + (c - 0.5) * 0.9 * du / block
                        + (0.18 + (a - 0.5) * 0.8) * dv / layer);
            let mut plate = (hu - du).min(hu + du).min(hv - dv).min(hv + dv).min(front);
            if plate <= solid {
                continue;
            }
            let bevel = layer.min(block) * (0.035 + 0.05 * c);
            plate = plate
                .min(front + hu - du - bevel)
                .min(front + hu + du - bevel)
                .min(front + hv - dv - bevel)
                .min(front + hv + dv - bevel);
            for j in 0..(2. * density).round() as u64 {
                let a = hash(seed.wrapping_add(100 + j * 3));
                let b = hash(seed.wrapping_add(101 + j * 3));
                plate = plate.min(
                    distance
                        + relief
                            * (0.3
                                + 0.8 * c
                                + (a - 0.5) * 1.5 * du / block
                                + (b - 0.5) * 1.3 * dv / layer),
                );
                if plate <= solid {
                    break;
                }
            }
            if let Some(wear) = wear.filter(|w| w.active())
                && plate > solid
            {
                // Distances used for metric chamfers are normalized independently
                // of the legacy (non-distance) min field, which stays unchanged.
                let mut planes = [(DVec3::ZERO, 0.); 21];
                planes[0] = (DVec3::X, cx + hu);
                planes[1] = (-DVec3::X, hu - cx);
                planes[2] = (DVec3::Y, cy + hv);
                planes[3] = (-DVec3::Y, hv - cy);
                let ax = relief * (c - 0.5) * 0.9 / block;
                let ay = relief * (0.18 + (a - 0.5) * 0.8) / layer;
                let n = DVec3::new(-ax, -ay, -1.);
                let len = n.length();
                planes[4] = (
                    n / len,
                    (relief * (0.25 + 0.75 * a) - ax * cx - ay * cy) / len,
                );
                let count = (2. * density).round() as usize;
                for j in 0..count {
                    let a = hash(seed.wrapping_add(100 + j as u64 * 3));
                    let b = hash(seed.wrapping_add(101 + j as u64 * 3));
                    let ax = relief * (a - 0.5) * 1.5 / block;
                    let ay = relief * (b - 0.5) * 1.3 / layer;
                    let n = DVec3::new(-ax, -ay, -1.);
                    let len = n.length();
                    planes[5 + j] = (
                        n / len,
                        (relief * (0.3 + 0.8 * c) - ax * cx - ay * cy) / len,
                    );
                }
                plate = wear.cut(point, seed, &planes[..5 + count], plate);
            }
            solid = solid.max(plate);
        }
    }
    solid
}

/// Complete overlapping support in fracture coordinates. Plane excursion is
/// bounded by relief, so increasing block size does not reveal a flat substrate.
/// This remains an authoring field; sampling and output quotas belong to caller.
pub(crate) fn continuous_plates_density(
    point: DVec3,
    seed: u64,
    layer: f64,
    block: f64,
    relief: f64,
    density: f64,
    wear: Option<&EdgeWear>,
) -> f64 {
    let [u, v, distance] = point.to_array();
    let ix = (u / block).floor() as i64;
    let iy = (v / layer).floor() as i64;
    let mut solid = distance - 0.35 * relief;
    for dy in -1i64..=1 {
        for dx in -1i64..=1 {
            let x = ix.wrapping_add(dx);
            let y = iy.wrapping_add(dy);
            let key = seed
                ^ (x as u64).wrapping_mul(0x517cc1b727220a95)
                ^ (y as u64).wrapping_mul(0x85ebca6b);
            let a = hash(key);
            let b = hash(key.wrapping_add(1));
            let c = hash(key.wrapping_add(2));
            let cx = (x as f64 + 0.5 + (a - 0.5) * 0.4) * block;
            let cy = (y as f64 + 0.5 + (b - 0.5) * 0.4) * layer;
            // Centers can drift at most0.2cells: these footprints overlap even
            // before the next neighboring support is considered.
            let hu = block * (0.8 + 0.15 * b);
            let hv = layer * (0.8 + 0.15 * c);
            let mut plate = (hu - (u - cx).abs()).min(hv - (v - cy).abs());
            if plate <= solid {
                continue;
            }
            let mut planes = [(DVec3::ZERO, 0.); 21];
            planes[..4].copy_from_slice(&[
                (DVec3::X, cx + hu),
                (-DVec3::X, hu - cx),
                (DVec3::Y, cy + hv),
                (-DVec3::Y, hv - cy),
            ]);
            let count = (2. * density).round() as usize;
            for j in 0..=count {
                let (ax, ay, projection) = if j == 0 {
                    (
                        relief * (c - 0.5) * 0.9 / block,
                        relief * (0.18 + (a - 0.5) * 0.8) / layer,
                        relief * (0.65 + 0.1 * a),
                    )
                } else {
                    let n = j as u64 - 1;
                    (
                        relief * (hash(key.wrapping_add(100 + n * 3)) - 0.5) * 1.5 / block,
                        relief * (hash(key.wrapping_add(101 + n * 3)) - 0.5) * 1.3 / layer,
                        relief * (0.65 + 0.1 * c),
                    )
                };
                let span = ax.abs() * hu + ay.abs() * hv;
                let gain = if span > 0. {
                    (0.35 * relief / span).min(1.)
                } else {
                    1.
                };
                let (ax, ay) = (ax * gain, ay * gain);
                let n = DVec3::new(-ax, -ay, -1.);
                let len = n.length();
                let plane = (n / len, (projection - ax * cx - ay * cy) / len);
                planes[4 + j] = plane;
                plate = plate.min(plane.1 - plane.0.dot(point));
                if plate <= solid {
                    break;
                }
            }
            if plate > solid
                && let Some(wear) = wear.filter(|w| w.active())
            {
                plate = wear.cut(point, key, &planes[..5 + count], plate);
            }
            solid = solid.max(plate);
        }
    }
    solid
}
