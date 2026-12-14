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
/// Scenes that store groom recipes instead of their strand meshes.
pub const SCENE_VERSION: u32 = 152;
/// Scenes whose groom recipes may set `wind_response`.
pub const WIND_SCENE_VERSION: u32 = 154;
pub const MAX_SEGMENTS: u8 = 64;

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
    /// Opacity of that shell under dense hair (0..1); it fades out toward
    /// the zone's feathered edge. Low values tint the skin (brows).
    #[serde(default = "one")]
    pub cap_opacity: f32,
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
    /// Combing that turns along a line (a brow: up at the inner end, out
    /// and down toward the tail): the direction blends from `comb` at
    /// `from` to `comb_end` at `to`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sweep: Option<Sweep>,
    /// Thickness of the hair mass (metres): each strand settles at its own
    /// height above the skin, so hair stacks instead of lying in one shell.
    #[serde(default)]
    pub volume: f32,
    /// Strand length at the zone's feathered edge, as a fraction of
    /// `length`: short fine hairs at a hairline (1 leaves it unchanged).
    #[serde(default = "one")]
    pub edge_length: f32,
    /// Weight of the strand. 0 keeps the grown shape (brows, lashes); above
    /// it each strand is draped like a hanging rope: it falls, wraps over the
    /// head and shoulders and rests on them.
    #[serde(default)]
    pub gravity: f32,
    /// Bend resistance of a draped strand: 0 limp, 1 springy.
    #[serde(default = "stiffness")]
    pub stiffness: f32,
    /// Guide strands per square centimetre; others follow the nearest guide,
    /// so hair gathers in locks. 0 lets every strand fall on its own.
    #[serde(default)]
    pub clumps: f32,
    /// How tightly a lock gathers toward its tip (0..1).
    #[serde(default = "half")]
    pub clump: f32,
    /// Curl radius (metres): 0 straight, 0.005 tight coils, 0.04 loose waves.
    #[serde(default)]
    pub curl: f32,
    /// Strand length per full turn (metres).
    #[serde(default = "wavelength")]
    pub curl_wavelength: f32,
    /// 0 a flat S-wave in one plane, 1 a round spiral coil.
    #[serde(default = "one")]
    pub curl_spiral: f32,
    /// Where along the strand the curl begins (0 root .. 0.9 near the tip).
    #[serde(default)]
    pub curl_start: f32,
    /// 1 identical regular curls, 0 every turn differs in size and phase.
    #[serde(default = "three_quarters")]
    pub curl_regularity: f32,
    /// Weight loosens the curl: 0 keeps it, 1 opens it toward the root,
    /// where the strand carries the most hair below it.
    #[serde(default)]
    pub curl_loosen: f32,
    /// Fraction of strands that stray from their lock, wavier and wilder
    /// toward the tip.
    #[serde(default)]
    pub frizz: f32,
    /// Points drawn per simulated segment on a smooth curve through them.
    #[serde(default = "smoothing")]
    pub smoothing: u8,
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
    /// Opt-in response to the world wind of the swinging strands, per second
    /// (0 ignores the wind; about 30 lets a breeze lift long hair). Each
    /// simulated point is dragged toward the air velocity where it is,
    /// relative to its own motion. Requires scene 154.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub wind_response: f32,
}
fn is_zero(v: &f32) -> bool {
    *v == 0.
}
fn max_default() -> u32 {
    20_000
}
fn one() -> f32 {
    1.
}
fn three_quarters() -> f32 {
    0.75
}
fn smoothing() -> u8 {
    3
}
fn stiffness() -> f32 {
    0.3
}
fn wavelength() -> f32 {
    0.03
}
fn taper() -> f32 {
    0.2
}
fn segments() -> u8 {
    16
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
            && unit(self.stiffness)
            && unit(self.clump)
            && self.clumps.is_finite()
            && (0. ..=100.).contains(&self.clumps)
            && self.curl.is_finite()
            && (0. ..=0.2).contains(&self.curl)
            && unit(self.curl_spiral)
            && self.curl_start.is_finite()
            && (0. ..=0.9).contains(&self.curl_start)
            && unit(self.curl_regularity)
            && unit(self.curl_loosen)
            && unit(self.frizz)
            && (1..=8).contains(&self.smoothing)
            && self.curl_wavelength.is_finite()
            && (0.002..=1.).contains(&self.curl_wavelength)
            && self.width.is_finite()
            && (0.00002..=0.02).contains(&self.width)
            && unit(self.taper)
            && (1..=MAX_SEGMENTS).contains(&self.segments)
            && self.clearance.is_finite()
            && (0. ..=0.05).contains(&self.clearance)
            && unit(self.cap_opacity)
            && self.volume.is_finite()
            && (0. ..=0.05).contains(&self.volume)
            && self.edge_length.is_finite()
            && (0.05..=1.).contains(&self.edge_length)
            && self.wind_response.is_finite()
            && (0. ..=120.).contains(&self.wind_response)
            && self.sweep.as_ref().is_none_or(|w| {
                w.from.offset.iter().chain(&w.to.offset).chain(&w.comb_end).all(|v| v.is_finite())
            });
        if !ok {
            return Err(invalid(
                "Groom needs 1..16 zones (1..32 bones, 0..8 planes), density 0.01..1000/cm², 1..60000 strands, length 0.5 mm..2 m, width 0.02..20 mm, 1..16 segments, wind response 0..120/s and bounded shape terms",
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

/// See [`Groom::sweep`].
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Sweep {
    pub from: Anchor,
    pub to: Anchor,
    pub comb_end: [f32; 3],
}

struct Root {
    at: Vec3,
    /// Height above the skin this strand settles at.
    layer: f32,
    normal: Vec3,
    dir: Vec3,
    weight: Weight,
    length: f32,
    phase: f32,
    strand: f32,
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
    let collide = |p: Vec3, reach: f32, gap: f32| -> (Vec3, Option<Vec3>) {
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
            if d < gap {
                return (p + n * (gap - d), Some(n));
            }
            if d < gap + reach {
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
    let sweep = match &groom.sweep {
        Some(w) => {
            let a = globals[bone(&w.from.bone)?].transform_point3(Vec3::ZERO) + Vec3::from(w.from.offset);
            let b = globals[bone(&w.to.bone)?].transform_point3(Vec3::ZERO) + Vec3::from(w.to.offset);
            Some((a, b, Vec3::from(w.comb_end)))
        }
        None => None,
    };
    let part = match &groom.part {
        Some(a) => {
            Some(globals[bone(&a.bone)?].transform_point3(Vec3::ZERO) + Vec3::from(a.offset))
        }
        None => None,
    };

    let mut roots = Vec::with_capacity(count as usize);
    let mut attempts = 0u32;
    while (roots.len() as u32) < count && attempts < count * 4 {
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
        let at: Vec3 = corners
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
        let comb = sweep.map_or(comb, |(a, b, end)| {
            let ab = b - a;
            let t = ((at - a).dot(ab) / ab.length_squared().max(1e-12)).clamp(0., 1.);
            comb.lerp(end, t)
        });
        let comb = part.map_or(comb, |p| (at - p).normalize_or_zero() + comb);
        // Feathered edge: shorter, finer hairs.
        let edge = groom.edge_length + (1. - groom.edge_length) * chance.clamp(0., 1.);
        let tangent =
            (comb - normal * comb.dot(normal)).normalize_or(normal.any_orthonormal_vector());
        roots.push(Root {
            at,
            normal,
            dir: (normal * groom.lift + tangent * (1. - groom.lift)).normalize_or(normal),
            layer: groom.clearance + groom.volume * rng.next() * chance.clamp(0., 1.),
            weight: blend_weights(corners, &bary),
            length: groom.length * edge * (1. - groom.length_variation * rng.next()),
            phase: rng.next() * std::f32::consts::TAU,
            strand: rng.next(),
        });
    }
    let grown = roots.len() as u32;
    // Centre line of a strand: grown along its combed direction, wrapping
    // over the skin, then (with weight) draped as a rope by follow-the-leader
    // relaxation: pull down, keep segment lengths and some bend, push out of
    // the skin.
    let shape = |r: &Root| -> Vec<Vec3> {
        let step = r.length / segments as f32;
        let mut line = vec![r.at];
        let mut dir = r.dir;
        let mut p = r.at;
        for _ in 0..segments {
            let prev = p;
            p += dir * step;
            if r.layer > 0. {
                let (q, skin) = collide(p, step, r.layer);
                p = q;
                dir = (p - prev).normalize_or(dir);
                if let Some(n) = skin {
                    dir = (dir - n * dir.dot(n).max(0.)).normalize_or(dir);
                }
            }
            line.push(p);
        }
        if groom.gravity <= 0. {
            return line;
        }
        let pull = step * (groom.gravity / 10.).min(2.) * 0.35;
        for _ in 0..48 {
            for i in 1..line.len() {
                let mut x = line[i] + Vec3::NEG_Y * pull;
                let base = line[i - 1];
                // The first segment keeps the root direction: hair leaves the
                // scalp at its lift angle, it does not hang from the root.
                let ahead = if i == 1 {
                    r.dir
                } else {
                    let along = (line[i - 1] - line[i - 2]).normalize_or(r.dir);
                    if (i - 1) as f32 * step < 0.07 {
                        // Combed direction carried over the skin.
                        let (_, skin) = collide(line[i - 1], step, r.layer);
                        skin.map_or(along, |n| {
                            (along - n * along.dot(n).max(0.)).normalize_or(along)
                        })
                    } else {
                        along
                    }
                };
                // The first centimetres keep their combed direction (root
                // stiffness), so hair stays where it was combed before it falls.
                let arc = (i - 1) as f32 * step;
                let held = (0.9 * (1. - arc / 0.07)).max(groom.stiffness * 0.6);
                x = x.lerp(base + ahead * step, held);
                x = base + (x - base).normalize_or(ahead) * step;
                if r.layer > 0. {
                    x = collide(x, 0., r.layer).0;
                }
                line[i] = x;
            }
        }
        line
    };
    // Locks: guide strands are shaped; the rest follow their nearest guide,
    // drawn toward it as they go.
    let guide_count = if groom.clumps > 0. {
        ((measure * per_unit * groom.clumps) as usize).clamp(1, roots.len())
    } else {
        roots.len()
    };
    let guides: Vec<Vec<Vec3>> = roots[..guide_count].iter().map(shape).collect();
    for (index, r) in roots.iter().enumerate() {
        let line = if index < guide_count {
            guides[index].clone()
        } else {
            let g = (0..guide_count)
                .min_by(|a, b| {
                    roots[*a]
                        .at
                        .distance_squared(r.at)
                        .total_cmp(&roots[*b].at.distance_squared(r.at))
                })
                .unwrap_or(0);
            let guide = &guides[g];
            let scale = r.length / roots[g].length.max(1e-5);
            (0..=segments)
                .map(|s| {
                    let t = s as f32 / segments as f32;
                    let own = r.at + (guide[s] - guide[0]) * scale;
                    let x = own.lerp(guide[s], groom.clump * t.powf(0.7));
                    if s > 0 && r.layer > 0. {
                        collide(x, 0., r.layer).0
                    } else {
                        x
                    }
                })
                .collect()
        };
        let line = curve(&line, groom.smoothing as usize);
        let line = curled(groom, r, &line, &mut rng);
        let base = positions.len() as u32;
        let side0 = r
            .dir
            .cross(r.normal)
            .normalize_or(r.normal.any_orthonormal_vector());
        let last = (line.len() - 1) as f32;
        for (s, p) in line.iter().enumerate() {
            let t = s as f32 / last;
            let dir = if s + 1 < line.len() {
                line[s + 1] - *p
            } else {
                *p - line[s - 1]
            }
            .normalize_or(r.dir);
            let side = dir.cross(r.normal).normalize_or(side0);
            let half = groom.width * 0.5 * (1. - (1. - groom.taper) * t);
            for sign in [-1f32, 1.] {
                positions.push((*p + side * half * sign).to_array());
                coords.push([
                    t,
                    r.strand,
                    (sign + 1.) * 0.5 * across * (1. - (1. - groom.taper) * t),
                ]);
                weights.push(r.weight.clone());
            }
            if s > 0 {
                let a = base + 2 * (s as u32 - 1);
                triangles.push([a, a + 1, a + 2]);
                triangles.push([a + 1, a + 3, a + 2]);
            }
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
            .filter(|e| e.0.iter().any(|&v| keep[v as usize] > 0.))
        {
            let mut tri = [0u32; 3];
            for (c, &v) in corners.iter().enumerate() {
                tri[c] = *map.entry(v).or_insert_with(|| {
                    let at = positions.len() as u32;
                    let pos = Vec3::from(rest[v as usize]) + normals[v as usize] * lift;
                    positions.push(pos.to_array());
                    // Opacity in z: full under dense hair, none at the edge.
                    let k = keep[v as usize].clamp(0., 1.);
                    coords.push([-1., 0.5, k * k * (3. - 2. * k) * groom.cap_opacity]);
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

/// Centripetal-free uniform Catmull-Rom through the simulated points, `per`
/// drawn points per segment: the strand bends smoothly, never at a corner.
fn curve(points: &[Vec3], per: usize) -> Vec<Vec3> {
    if per <= 1 || points.len() < 3 {
        return points.to_vec();
    }
    let n = points.len();
    let at = |i: isize| -> Vec3 {
        if i < 0 {
            points[0] * 2. - points[1]
        } else if i as usize >= n {
            points[n - 1] * 2. - points[n - 2]
        } else {
            points[i as usize]
        }
    };
    let mut out = Vec::with_capacity((n - 1) * per + 1);
    for i in 0..n - 1 {
        let (p0, p1, p2, p3) = (
            at(i as isize - 1),
            at(i as isize),
            at(i as isize + 1),
            at(i as isize + 2),
        );
        for k in 0..per {
            let t = k as f32 / per as f32;
            let (t2, t3) = (t * t, t * t * t);
            out.push(
                0.5 * (p1 * 2.
                    + (p2 - p0) * t
                    + (p0 * 2. - p1 * 5. + p2 * 4. - p3) * t2
                    + (p1 * 3. - p0 - p2 * 3. + p3) * t3),
            );
        }
    }
    out.push(points[n - 1]);
    out
}

/// Adds the strand's curl (a coil or a flat wave around its centre line, in
/// a frame carried along the curve so it never flips) and frizz.
fn curled(groom: &Groom, r: &Root, line: &[Vec3], rng: &mut Rng) -> Vec<Vec3> {
    let frizzy = rng.next() < groom.frizz;
    if groom.curl <= 0. && !frizzy {
        return line.to_vec();
    }
    let n = line.len();
    let mut side = r
        .dir
        .cross(r.normal)
        .normalize_or(r.normal.any_orthonormal_vector());
    let mut travelled = 0f32;
    let mut phase = r.phase;
    let mut radius = groom.curl * (1. + (rng.next() - 0.5) * (1. - groom.curl_regularity));
    let jitter = 1. - groom.curl_regularity;
    let mut out = Vec::with_capacity(n);
    for i in 0..n {
        let t = i as f32 / (n - 1).max(1) as f32;
        let dir = if i + 1 < n {
            line[i + 1] - line[i]
        } else {
            line[i] - line[i - 1]
        }
        .normalize_or(r.dir);
        side = (side - dir * side.dot(dir)).normalize_or(dir.any_orthonormal_vector());
        let up = dir.cross(side);
        if i > 0 {
            let step = line[i].distance(line[i - 1]);
            travelled += step;
            phase += step / groom.curl_wavelength
                * std::f32::consts::TAU
                * (1. + (rng.next() - 0.5) * jitter * 0.6);
            radius += (groom.curl * (1. + (rng.next() - 0.5) * jitter) - radius) * 0.1;
        }
        let start = ((t - groom.curl_start) / 0.15).clamp(0., 1.);
        let envelope =
            start * start * (3. - 2. * start) * (1. - groom.curl_loosen * (1. - t)).max(0.);
        let mut offset =
            (side * phase.cos() + up * phase.sin() * groom.curl_spiral) * radius * envelope;
        if frizzy {
            let k = t * t * groom.length * 0.08;
            offset += (side * (travelled * 97. + r.phase).sin()
                + up * (travelled * 71. + r.strand * 9.).cos())
                * k;
        }
        out.push(line[i] + offset);
    }
    out
}

/// A groom as a scene stores it: the strands are regrown from the body on
/// load, so files hold a few hundred bytes instead of the strand mesh.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Recipe {
    pub asset: String,
    pub body: String,
    pub groom: Groom,
    /// The material the asset had when saved (it may have been edited).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub material: Option<Material>,
}

pub(crate) fn validate_scene(scene: &crate::model::Scene) -> Result<()> {
    if scene.grooms.is_empty() {
        return Ok(());
    }
    if scene.version < SCENE_VERSION {
        return Err(invalid(format!(
            "Groom recipes require scene{SCENE_VERSION} or newer"
        )));
    }
    let mut ids = std::collections::BTreeSet::new();
    for r in &scene.grooms {
        r.groom.validate()?;
        if r.groom.wind_response > 0. && scene.version < WIND_SCENE_VERSION {
            return Err(invalid(format!(
                "Groom wind_response requires scene{WIND_SCENE_VERSION} or newer"
            )));
        }
        if let Some(m) = &r.material {
            m.validate()?;
        }
        if !ids.insert(r.asset.as_str()) {
            return Err(invalid(format!("Duplicate groom recipe {}", r.asset)));
        }
    }
    Ok(())
}

/// Regrows every recipe whose strand asset is missing (a loaded file).
pub(crate) fn materialize(scene: &mut crate::model::Scene) -> Result<()> {
    let recipes = scene.grooms.clone();
    for r in &recipes {
        if scene.meshes.assets.iter().any(|a| a.id == r.asset) {
            continue;
        }
        let body = scene
            .meshes
            .assets
            .iter()
            .find(|a| a.id == r.body)
            .ok_or_else(|| invalid(format!("Groom {} needs body asset {}", r.asset, r.body)))?;
        let (mut asset, _) = grow(body, &r.asset, &r.groom)?;
        if let Some(m) = &r.material {
            asset.material = m.clone();
        }
        scene.meshes.assets.push(asset);
    }
    Ok(())
}

/// The scene as written to a file: groom strands are left out and their
/// recipes keep the current material. Recipes whose asset was removed are
/// dropped. None when the scene stores no recipe.
pub(crate) fn without_outputs(scene: &crate::model::Scene) -> Option<crate::model::Scene> {
    if scene.grooms.is_empty() {
        return None;
    }
    let mut copy = scene.clone();
    copy.grooms.retain(|r| scene.meshes.assets.iter().any(|a| a.id == r.asset));
    for r in &mut copy.grooms {
        if let Some(a) = scene.meshes.assets.iter().find(|a| a.id == r.asset) {
            r.material = Some(a.material.clone());
        }
    }
    let stored: std::collections::BTreeSet<String> =
        copy.grooms.iter().map(|r| r.asset.clone()).collect();
    copy.meshes.assets.retain(|a| !stored.contains(&a.id));
    Some(copy)
}
