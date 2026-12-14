//! Grooms: hair strands grown from a region of a rigged body. The result is
//! an ordinary asset rigged to the same skeleton (each strand takes the skin
//! weights of its root), so it is attached to a creature like the eyes and
//! deforms with brows, lids, lips and scalp.
use crate::materials::{Material, hair::Hair};
use crate::meshes::{Asset, Geometry, Rig, Shading, Weight};
use crate::model::{Result, invalid};
use glam::Vec3;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::sync::Arc;

pub const MAX_STRANDS: u32 = 60_000;
pub const MAX_SEGMENTS: u8 = 16;

/// A half-space: points with `(p - anchor) · normal >= 0` are inside.
/// `anchor` is the rest position of `bone` plus `offset`; offset and normal
/// are in rest (model) axes, so the plane follows each body's proportions.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Plane {
    pub bone: String,
    #[serde(default)]
    pub offset: [f32; 3],
    pub normal: [f32; 3],
}
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Anchor {
    pub bone: String,
    #[serde(default)]
    pub offset: [f32; 3],
}
/// A ball around a bone's rest position: skin inside it is kept.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Sphere {
    pub bone: String,
    #[serde(default)]
    pub offset: [f32; 3],
    pub radius: f32,
    /// Measure `radius` from the closest selected skin instead of the centre:
    /// keeps a band of that thickness (an eyelid margin around an eyeball of
    /// any size).
    #[serde(default)]
    pub nearest: bool,
}
/// Skin that belongs to all listed bones' influence (summed weight at least
/// `min_weight`) and lies inside every plane.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Zone {
    pub bones: Vec<String>,
    #[serde(default = "half")]
    pub min_weight: f32,
    #[serde(default)]
    pub planes: Vec<Plane>,
    #[serde(default)]
    pub spheres: Vec<Sphere>,
    /// Strand density fades to zero over this distance (metres) inside each
    /// plane, so a zone has soft edges instead of a cut-out border.
    #[serde(default)]
    pub feather: f32,
}
fn half() -> f32 {
    0.5
}
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Groom {
    /// Emitting skin: union of zones.
    pub zones: Vec<Zone>,
    /// Grow from the border of the selected skin (a lash line, a hairline)
    /// instead of its surface; `density` is then strands per centimetre.
    #[serde(default)]
    pub rim: bool,
    /// Also lay a thin shell of root-coloured skin under the strands, so the
    /// scalp never shows through between them.
    #[serde(default)]
    pub cap: bool,
    /// Strands per square centimetre of emitting skin.
    pub density: f32,
    #[serde(default = "max_default")]
    pub max_strands: u32,
    /// Strand length in metres, and its random spread (0..1).
    pub length: f32,
    #[serde(default)]
    pub length_variation: f32,
    /// 1 leaves the root along the skin normal, 0 lies flat along `comb`.
    #[serde(default = "half")]
    pub lift: f32,
    /// Combing direction in rest axes (projected onto the skin at the root).
    pub comb: [f32; 3],
    /// A parting point (bone rest position plus offset): strands are also
    /// combed away from it, so hair parts there and clears the face.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub part: Option<Anchor>,
    /// Bend toward −Y per metre of strand.
    #[serde(default)]
    pub gravity: f32,
    /// Waviness amplitude (metres) and wavelength (metres).
    #[serde(default)]
    pub curl: f32,
    #[serde(default = "wavelength")]
    pub curl_wavelength: f32,
    /// Ribbon width at the root (metres); tapers to `taper` of it at the tip.
    pub width: f32,
    #[serde(default = "taper")]
    pub taper: f32,
    #[serde(default = "segments")]
    pub segments: u8,
    /// Keep strands outside the body's skin by this margin (metres).
    #[serde(default)]
    pub clearance: f32,
    #[serde(default)]
    pub seed: u32,
    #[serde(default)]
    pub hair: Hair,
}
fn max_default() -> u32 {
    20_000
}
fn wavelength() -> f32 {
    0.03
}
fn taper() -> f32 {
    0.2
}
fn segments() -> u8 {
    5
}
fn unit(v: f32) -> bool {
    v.is_finite() && (0. ..=1.).contains(&v)
}
impl Groom {
    pub fn validate(&self) -> Result<()> {
        self.hair.validate()?;
        let ok = !self.zones.is_empty()
            && self.zones.len() <= 16
            && self.zones.iter().all(|z| {
                !z.bones.is_empty()
                    && z.bones.len() <= 32
                    && unit(z.min_weight)
                    && z.planes.len() <= 8
                    && z.spheres.len() <= 4
                    && z.spheres.iter().all(|b| {
                        b.offset.iter().all(|v| v.is_finite())
                            && b.radius.is_finite()
                            && (0.0001..=2.).contains(&b.radius)
                    })
                    && z.feather.is_finite()
                    && (0. ..=0.05).contains(&z.feather)
                    && z.planes.iter().all(|p| {
                        p.offset.iter().chain(&p.normal).all(|v| v.is_finite())
                            && Vec3::from(p.normal).length() > 1e-4
                    })
            })
            && self.density.is_finite()
            && (0.01..=1000.).contains(&self.density)
            && (1..=MAX_STRANDS).contains(&self.max_strands)
            && self.length.is_finite()
            && (0.0005..=2.).contains(&self.length)
            && unit(self.length_variation)
            && unit(self.lift)
            && self.comb.iter().all(|v| v.is_finite())
            && self
                .part
                .as_ref()
                .is_none_or(|a| a.offset.iter().all(|v| v.is_finite()))
            && self.gravity.is_finite()
            && (0. ..=50.).contains(&self.gravity)
            && self.curl.is_finite()
            && (0. ..=0.2).contains(&self.curl)
            && self.curl_wavelength.is_finite()
            && (0.002..=1.).contains(&self.curl_wavelength)
            && self.width.is_finite()
            && (0.00002..=0.02).contains(&self.width)
            && unit(self.taper)
            && (1..=MAX_SEGMENTS).contains(&self.segments)
            && self.clearance.is_finite()
            && (0. ..=0.05).contains(&self.clearance);
        if !ok {
            return Err(invalid(
                "Groom needs 1..16 zones (1..32 bones, 0..8 planes), density 0.01..1000/cm², 1..60000 strands, length 0.5 mm..2 m, width 0.02..20 mm, 1..16 segments and bounded shape terms",
            ));
        }
        Ok(())
    }
}

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> f32 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        ((z ^ (z >> 31)) >> 40) as f32 / (1u64 << 24) as f32
    }
}

/// Grows the groom on `body` and returns a hair asset rigged like it.
pub fn grow(body: &Asset, id: &str, groom: &Groom) -> Result<(Asset, serde_json::Value)> {
    groom.validate()?;
    let rig = body
        .rig
        .as_ref()
        .ok_or_else(|| invalid("Groom body needs a rig"))?;
    let rest = body
        .geometry
        .material_coordinates
        .as_deref()
        .unwrap_or(&body.geometry.positions);
    let globals = rig.bind_globals();
    let bone = |name: &str| -> Result<usize> {
        rig.bones
            .iter()
            .position(|b| b.name == name)
            .ok_or_else(|| invalid(format!("Groom bone {name} is not in the rig")))
    };
    // Vertex membership in the union of zones, as a keep probability.
    let mut keep = vec![0f32; rest.len()];
    for zone in &groom.zones {
        let bones = zone
            .bones
            .iter()
            .map(|b| bone(b).map(|i| i as u8))
            .collect::<Result<Vec<_>>>()?;
        let planes = zone
            .planes
            .iter()
            .map(|p| {
                let at =
                    globals[bone(&p.bone)?].transform_point3(Vec3::ZERO) + Vec3::from(p.offset);
                Ok((at, Vec3::from(p.normal).normalize()))
            })
            .collect::<Result<Vec<_>>>()?;
        let spheres = zone
            .spheres
            .iter()
            .map(|b| {
                let at =
                    globals[bone(&b.bone)?].transform_point3(Vec3::ZERO) + Vec3::from(b.offset);
                Ok((at, b.radius, b.nearest))
            })
            .collect::<Result<Vec<_>>>()?;
        let mut picked = Vec::new();
        for (v, w) in rig.weights.iter().enumerate() {
            let share: f32 = w
                .influences()
                .filter(|(j, _)| bones.contains(j))
                .map(|(_, x)| x)
                .sum();
            if share < zone.min_weight || share <= 0. {
                continue;
            }
            let p = Vec3::from(rest[v]);
            if spheres
                .iter()
                .any(|(c, r, near)| !near && p.distance(*c) > *r)
            {
                continue;
            }
            let mut k = 1f32;
            for (a, n) in &planes {
                let d = (p - *a).dot(*n);
                k *= if zone.feather > 0. {
                    let x = (d / zone.feather).clamp(0., 1.);
                    x * x * (3. - 2. * x)
                } else {
                    f32::from(d >= 0.)
                };
            }
            picked.push((v, k));
        }
        let floor: Vec<f32> = spheres
            .iter()
            .map(|(c, _, _)| {
                picked
                    .iter()
                    .map(|(v, _)| Vec3::from(rest[*v]).distance(*c))
                    .fold(f32::INFINITY, f32::min)
            })
            .collect();
        for (v, k) in picked {
            let p = Vec3::from(rest[v]);
            if spheres
                .iter()
                .zip(&floor)
                .any(|((c, r, near), f)| *near && p.distance(*c) > f + r)
            {
                continue;
            }
            keep[v] = keep[v].max(k);
        }
    }
    let mut normals = vec![Vec3::ZERO; rest.len()];
    for t in &body.geometry.triangles {
        let [a, b, c] = t.map(|i| Vec3::from(rest[i as usize]));
        let face = (b - a).cross(c - a);
        for &i in t {
            normals[i as usize] += face;
        }
    }
    for n in &mut normals {
        *n = n.normalize_or_zero();
    }
    // Emitters: triangles (surface) or open edges (rim), with their measure.
    let emitters: Vec<(Vec<u32>, f32)> = if groom.rim {
        // Edges of selected skin that touch a triangle reaching outside it.
        let mut border = std::collections::HashSet::<(u32, u32)>::new();
        for t in &body.geometry.triangles {
            if t.iter().all(|&i| keep[i as usize] > 0.) {
                continue;
            }
            for e in 0..3 {
                let (a, b) = (t[e], t[(e + 1) % 3]);
                if keep[a as usize] > 0. && keep[b as usize] > 0. {
                    border.insert((a.min(b), a.max(b)));
                }
            }
        }
        let mut edges: Vec<_> = border.into_iter().collect();
        edges.sort_unstable();
        edges
            .into_iter()
            .map(|(a, b)| {
                let len = (Vec3::from(rest[a as usize]) - Vec3::from(rest[b as usize])).length();
                (vec![a, b], len)
            })
            .collect()
    } else {
        body.geometry
            .triangles
            .iter()
            .filter(|t| t.iter().all(|&i| keep[i as usize] > 0.))
            .map(|t| {
                let [a, b, c] = t.map(|i| Vec3::from(rest[i as usize]));
                (t.to_vec(), (b - a).cross(c - a).length() * 0.5)
            })
            .collect()
    };
    let measure: f32 = emitters.iter().map(|e| e.1).sum();
    if emitters.is_empty() || measure <= 0. {
        return Err(invalid("Groom zones select no skin"));
    }
    let per_unit = if groom.rim { 1e2 } else { 1e4 };
    let count = ((measure * per_unit * groom.density) as u32).clamp(1, groom.max_strands);
    // Skin collision: nearest rest vertex in a uniform grid; strands are
    // pushed out along its normal to `clearance`.
    let cell = 0.012f32;
    let key = |p: Vec3| (p / cell).floor().as_ivec3();
    let mut grid = std::collections::HashMap::<glam::IVec3, Vec<u32>>::new();
    for (v, p) in rest.iter().enumerate() {
        grid.entry(key(Vec3::from(*p))).or_default().push(v as u32);
    }
    // Returns the pushed-out point and, while the strand is still within a
    // segment of the skin, the skin normal there (to keep it hugging).
    let collide = |p: Vec3, reach: f32| -> (Vec3, Option<Vec3>) {
        let c = key(p);
        let mut best = (f32::INFINITY, 0u32);
        for x in -1..=1 {
            for y in -1..=1 {
                for z in -1..=1 {
                    if let Some(list) = grid.get(&(c + glam::IVec3::new(x, y, z))) {
                        for &v in list {
                            let d = Vec3::from(rest[v as usize]).distance_squared(p);
                            if d < best.0 {
                                best = (d, v);
                            }
                        }
                    }
                }
            }
        }
        if best.0.is_finite() {
            let v = Vec3::from(rest[best.1 as usize]);
            let n = normals[best.1 as usize];
            let d = (p - v).dot(n);
            if d < groom.clearance {
                return (p + n * (groom.clearance - d), Some(n));
            }
            if d < groom.clearance + reach {
                return (p, Some(n));
            }
        }
        (p, None)
    };
    let mut rng = Rng(u64::from(groom.seed).wrapping_mul(0x2545_F491_4F6C_DD1D) ^ 0xA5A5);
    let cumulative: Vec<f32> = emitters
        .iter()
        .scan(0., |s, e| {
            *s += e.1;
            Some(*s)
        })
        .collect();
    let segments = groom.segments as usize;
    let mut positions = Vec::with_capacity(count as usize * (segments + 1) * 2);
    let mut coords = Vec::with_capacity(positions.capacity());
    let mut weights: Vec<Weight> = Vec::with_capacity(positions.capacity());
    let mut triangles = Vec::with_capacity(count as usize * segments * 2);
    let blend_weights = |corners: &[u32], bary: &[f32]| -> Weight {
        let mut blend: Vec<(u8, f32)> = Vec::new();
        for (c, &i) in corners.iter().enumerate() {
            for (j, x) in rig.weights[i as usize].influences() {
                match blend.iter_mut().find(|b| b.0 == j) {
                    Some(b) => b.1 += x * bary[c],
                    None => blend.push((j, x * bary[c])),
                }
            }
        }
        blend.sort_by(|a, b| b.1.total_cmp(&a.1));
        blend.truncate(4);
        let sum: f32 = blend.iter().map(|b| b.1).sum::<f32>().max(1e-6);
        let mut weight = Weight {
            joints: [0; 4],
            weights: [0.; 4],
            extra: None,
        };
        for (c, (j, x)) in blend.iter().enumerate() {
            weight.joints[c] = *j;
            weight.weights[c] = x / sum;
        }
        weight
    };
    // Fake hairs across each ribbon: the shader draws one per 80 µm of width.
    let across = groom.width / 0.00008;
    let comb = Vec3::from(groom.comb);
    let part = match &groom.part {
        Some(a) => {
            Some(globals[bone(&a.bone)?].transform_point3(Vec3::ZERO) + Vec3::from(a.offset))
        }
        None => None,
    };
    let mut grown = 0u32;
    let mut attempts = 0u32;
    while grown < count && attempts < count * 4 {
        attempts += 1;
        let pick = rng.next() * measure;
        let k = cumulative
            .partition_point(|c| *c < pick)
            .min(emitters.len() - 1);
        let corners = &emitters[k].0;
        let bary: Vec<f32> = if corners.len() == 2 {
            let u = rng.next();
            vec![1. - u, u]
        } else {
            let (mut u, mut v) = (rng.next(), rng.next());
            if u + v > 1. {
                (u, v) = (1. - u, 1. - v);
            }
            vec![1. - u - v, u, v]
        };
        let chance: f32 = corners
            .iter()
            .zip(&bary)
            .map(|(&i, b)| keep[i as usize] * b)
            .sum();
        if rng.next() > chance {
            continue;
        }
        grown += 1;
        let root: Vec3 = corners
            .iter()
            .zip(&bary)
            .map(|(&i, b)| Vec3::from(rest[i as usize]) * *b)
            .sum();
        let normal = corners
            .iter()
            .zip(&bary)
            .map(|(&i, b)| normals[i as usize] * *b)
            .sum::<Vec3>()
            .normalize_or(Vec3::Y);
        let weight = blend_weights(corners, &bary);
        let comb = part.map_or(comb, |at| (root - at).normalize_or_zero() + comb);
        let tangent =
            (comb - normal * comb.dot(normal)).normalize_or(normal.any_orthonormal_vector());
        let mut dir = (normal * groom.lift + tangent * (1. - groom.lift)).normalize_or(normal);
        let side0 = dir
            .cross(normal)
            .normalize_or(tangent.cross(normal).normalize_or(Vec3::X));
        let length = groom.length * (1. - groom.length_variation * rng.next());
        let step = length / segments as f32;
        let phase = rng.next() * std::f32::consts::TAU;
        let strand = rng.next();
        let base = positions.len() as u32;
        let mut p = root;
        let mut prev = root;
        for s in 0..=segments {
            let t = s as f32 / segments as f32;
            if s > 0 {
                dir = (dir + Vec3::NEG_Y * groom.gravity * step).normalize_or(dir);
                p += dir * step;
                if groom.clearance > 0. {
                    let (q, skin) = collide(p, step);
                    p = q;
                    dir = (p - prev).normalize_or(dir);
                    // Near the skin, drop the outward part of the direction so
                    // the strand wraps around the head before it falls.
                    if let Some(n) = skin {
                        dir = (dir - n * dir.dot(n).max(0.)).normalize_or(dir);
                    }
                }
            }
            let side = dir.cross(normal).normalize_or(side0);
            let wave = dir.cross(side).normalize_or(normal);
            let curl = if groom.curl > 0. {
                wave * (groom.curl
                    * t
                    * (t * length / groom.curl_wavelength * std::f32::consts::TAU + phase).sin())
                    + side
                        * (groom.curl
                            * t
                            * (t * length / groom.curl_wavelength * std::f32::consts::TAU + phase)
                                .cos())
            } else {
                Vec3::ZERO
            };
            let half = groom.width * 0.5 * (1. - (1. - groom.taper) * t);
            for sign in [-1f32, 1.] {
                positions.push((p + curl + side * half * sign).to_array());
                coords.push([
                    t,
                    strand,
                    (sign + 1.) * 0.5 * across * (1. - (1. - groom.taper) * t),
                ]);
                weights.push(weight.clone());
            }
            if s > 0 {
                let a = base + 2 * (s as u32 - 1);
                triangles.push([a, a + 1, a + 2]);
                triangles.push([a + 1, a + 3, a + 2]);
            }
            prev = p;
        }
    }
    // Root-coloured shell under the strands.
    if groom.cap && !groom.rim {
        let lift = (groom.clearance * 0.5).max(0.0004);
        let mut map = std::collections::HashMap::<u32, u32>::new();
        // Only fully kept skin: a feathered border stays uncovered, so the
        // shell never shows a hard edge in front of the strands.
        for (corners, _) in emitters
            .iter()
            .filter(|e| e.0.iter().all(|&v| keep[v as usize] >= 0.999))
        {
            let mut tri = [0u32; 3];
            for (c, &v) in corners.iter().enumerate() {
                tri[c] = *map.entry(v).or_insert_with(|| {
                    let at = positions.len() as u32;
                    let pos = Vec3::from(rest[v as usize]) + normals[v as usize] * lift;
                    positions.push(pos.to_array());
                    coords.push([-1., 0.5, 0.]);
                    weights.push(rig.weights[v as usize].clone());
                    at
                });
            }
            triangles.push(tri);
        }
    }
    let asset = Asset {
        id: id.to_string(),
        geometry: Arc::new(Geometry {
            positions,
            triangles,
            material_coordinates: Some(coords),
            material_edge: None,
        }),
        shading: Shading::Smooth,
        material: Material {
            hair: Some(groom.hair),
            ..Default::default()
        },
        rig: Some(Arc::new(Rig {
            bones: rig.bones.clone(),
            weights,
        })),
        clips: Vec::new(),
    };
    asset.validate()?;
    let report = serde_json::json!({
        "asset": id,
        "strands": grown,
        "emitting_measure": measure * per_unit,
        "vertices": asset.geometry.positions.len(),
        "triangles": asset.geometry.triangles.len(),
    });
    Ok((asset, report))
}
