//! Source-owned 3D moss field shared by coating geometry and material shading.
use crate::model::{Result, invalid};
use glam::Vec3;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

pub const SCENE_VERSION: u32 = 127;
pub const LEAFLETS_SCENE_VERSION: u32 = 128;
pub const TUFTS_SCENE_VERSION: u32 = 129;
pub const GRANULES_SCENE_VERSION: u32 = 130;
pub const WORDS: usize = 6;

/// Shaded cellular cushions; independent of source coating and tuft geometry.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct Granules {
    pub scale_m: f32,
    pub height_m: f32,
    pub color_variation: f32,
    /// Seeded fraction of dark cells, not an exact percentage of visible pixels.
    pub dark_fraction: f32,
    pub dark_strength: f32,
}
impl Default for Granules {
    fn default() -> Self {
        Self {
            scale_m: 0.008,
            height_m: 0.0008,
            color_variation: 0.3,
            dark_fraction: 0.05,
            dark_strength: 0.9,
        }
    }
}
impl Granules {
    fn validate(&self) -> Result<()> {
        if !self.scale_m.is_finite()
            || !(0.001..=10000.).contains(&self.scale_m)
            || !self.height_m.is_finite()
            || !(0. ..=0.25).contains(&self.height_m)
            || [self.color_variation, self.dark_fraction, self.dark_strength]
                .iter()
                .any(|v| !v.is_finite() || !(0. ..=1.).contains(v))
        {
            return Err(invalid(
                "Moss granules require finite scale0.001..10000m, height0..0.25m and color/fraction/strength0..1",
            ));
        }
        Ok(())
    }
    fn sample(&self, p: Vec3, footprint: f32, seed: u32) -> (f32, f32, f32) {
        let visible = 1. - smooth(0.25, 0.8, footprint / self.scale_m);
        if visible == 0. {
            return (0., 0., 0.);
        }
        let mut q = p / self.scale_m;
        let low = q * 0.37;
        q += (Vec3::new(
            noise(low, seed.wrapping_add(509)),
            noise(low, seed.wrapping_add(521)),
            noise(low, seed.wrapping_add(541)),
        ) - Vec3::splat(0.5))
            * 0.65;
        let cell = q.floor().as_ivec3().to_array();
        let local = q - q.floor() - Vec3::splat(0.5);
        // Both profiles vanish smoothly at cell boundaries despite random amplitudes.
        let jitter = (Vec3::new(
            hash(cell, seed.wrapping_add(577)),
            hash(cell, seed.wrapping_add(587)),
            hash(cell, seed.wrapping_add(599)),
        ) - Vec3::splat(0.5))
            * 0.24;
        let radius = 0.25 + 0.1 * hash(cell, seed.wrapping_add(607));
        let r = ((local - jitter) * Vec3::new(1., 1.1, 1.)).length() / radius;
        let edge = local.abs();
        let window = (1. - smooth(0.43, 0.5, edge.x))
            * (1. - smooth(0.43, 0.5, edge.y))
            * (1. - smooth(0.43, 0.5, edge.z));
        let mound = 1. - smooth(0.08, 1., r);
        let tint = hash(cell, seed.wrapping_add(557));
        let selected = if self.dark_fraction == 1.
            || hash(cell, seed.wrapping_add(569)) < self.dark_fraction
        {
            1.
        } else {
            0.
        };
        let color_delta =
            self.color_variation * ((mound - 0.5) * 0.5 + (tint - 0.5) * 0.3 * window) * visible;
        let dark = selected * mound * self.dark_strength * visible;
        let height = (mound * (0.7 + 0.3 * tint) - 0.5) * self.height_m * visible;
        (color_delta, dark, height)
    }
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct Tufts {
    pub density_per_m2: f64,
    pub height_m: f64,
    pub spread_m: f64,
    pub leaf_length_m: f64,
    pub leaf_width_m: f64,
    pub shoots: u16,
    pub leaf_pairs: u16,
    pub pendant: f64,
    /// Fraction of height occupied by a compact cushion under the short shoots.
    #[serde(default)]
    pub cushion_fraction: f64,
    /// Source-local sphere; None requests the entire woody surface.
    pub region: Option<[f64; 4]>,
}
impl Default for Tufts {
    fn default() -> Self {
        Self {
            density_per_m2: 700.,
            height_m: 0.02,
            spread_m: 0.012,
            leaf_length_m: 0.0035,
            leaf_width_m: 0.0008,
            shoots: 5,
            leaf_pairs: 4,
            pendant: 0.25,
            cushion_fraction: 0.,
            region: Some([0., 1., 0., 0.35]),
        }
    }
}
impl Tufts {
    /// A sparse whole-tree starting point, not an automatic density limit or LOD.
    pub fn whole_tree() -> Self {
        Self {
            density_per_m2: 0.2,
            height_m: 0.02,
            spread_m: 0.025,
            shoots: 2,
            leaf_pairs: 3,
            cushion_fraction: 0.65,
            region: None,
            ..Self::default()
        }
    }

    /// Shared by authoring cost display and mesh admission; safe for all u16 counts.
    pub fn mesh_cost(&self) -> (u64, u64) {
        let shoots = if self.cushion_fraction == 1. {
            0
        } else {
            u64::from(self.shoots)
        };
        let body = u64::from(self.cushion_fraction > 0.);
        (
            shoots * (12 + 12 * u64::from(self.leaf_pairs)) + body * 98,
            shoots * (20 + 16 * u64::from(self.leaf_pairs)) + body * 192,
        )
    }

    pub fn validate(&self) -> Result<()> {
        if !self.density_per_m2.is_finite()
            || self.density_per_m2 <= 0.
            || [
                self.height_m,
                self.spread_m,
                self.leaf_length_m,
                self.leaf_width_m,
            ]
            .iter()
            .any(|v| !v.is_finite() || *v <= 0. || *v > 10000.)
            || self.shoots == 0
            || self.leaf_pairs == 0
            || !self.pendant.is_finite()
            || !(0. ..=1.).contains(&self.pendant)
            || !self.cushion_fraction.is_finite()
            || !(0. ..=1.).contains(&self.cushion_fraction)
            || self
                .region
                .is_some_and(|r| r.iter().any(|v| !v.is_finite() || v.abs() > 10000.) || r[3] <= 0.)
        {
            return Err(invalid(
                "Moss tufts require finite positive density/dimensions/counts, pendant0..1 and a finite positive local region radius",
            ));
        }
        Ok(())
    }
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct Moss {
    pub seed: u32,
    /// Monotonic density control; exact none/full endpoints, not measured area.
    pub coverage: f32,
    pub patch_size_m: f32,
    pub fragmentation: f32,
    pub edge_softness: f32,
    pub thickness_m: f32,
    pub relief_scale_m: f32,
    pub micro_scale_m: f32,
    pub micro_height_m: f32,
    /// Optional pigmented microleaf motifs; zero preserves the original field.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub leaflet_contrast: f32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tufts: Option<Tufts>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub granules: Option<Granules>,
    pub roughness: f32,
    /// Linear material multipliers, using the plant's existing wood tint.
    pub dark: [f32; 3],
    pub light: [f32; 3],
}
impl Default for Moss {
    fn default() -> Self {
        Self {
            seed: 38491,
            coverage: 0.4,
            patch_size_m: 2.,
            fragmentation: 0.65,
            edge_softness: 0.07,
            thickness_m: 0.0025,
            relief_scale_m: 0.85,
            micro_scale_m: 0.015,
            micro_height_m: 0.0015,
            roughness: 0.99,
            dark: [0.018, 0.045, 0.009],
            light: [0.08, 0.17, 0.028],
            leaflet_contrast: 0.,
            tufts: None,
            granules: None,
        }
    }
}
fn is_zero(value: &f32) -> bool {
    *value == 0.
}
#[derive(Clone, Copy, Debug, Serialize)]
pub struct Fields {
    pub mask: f32,
    pub offset_m: f32,
    pub micro: f32,
    pub variation: f32,
    pub height_m: f32,
}
fn smooth(a: f32, b: f32, x: f32) -> f32 {
    let t = ((x - a) / (b - a)).clamp(0., 1.);
    t * t * (3. - 2. * t)
}
fn hash(p: [i32; 3], seed: u32) -> f32 {
    let mut h = (p[0] as u32).wrapping_mul(1597334677)
        ^ (p[1] as u32).wrapping_mul(3812015801)
        ^ (p[2] as u32).wrapping_mul(2798796415)
        ^ seed;
    h = (h ^ (h >> 16)).wrapping_mul(2246822519);
    h = (h ^ (h >> 13)).wrapping_mul(3266489917);
    h ^= h >> 16;
    (h & 16777215) as f32 / 16777215.
}
fn noise(p: Vec3, seed: u32) -> f32 {
    let cell = p.floor().as_ivec3();
    let f = p - p.floor();
    let w = f * f * (Vec3::splat(3.) - 2. * f);
    let at = |x, y, z| {
        hash(
            [
                cell.x.wrapping_add(x),
                cell.y.wrapping_add(y),
                cell.z.wrapping_add(z),
            ],
            seed,
        )
    };
    let a = at(0, 0, 0) + (at(1, 0, 0) - at(0, 0, 0)) * w.x;
    let b = at(0, 1, 0) + (at(1, 1, 0) - at(0, 1, 0)) * w.x;
    let c = at(0, 0, 1) + (at(1, 0, 1) - at(0, 0, 1)) * w.x;
    let d = at(0, 1, 1) + (at(1, 1, 1) - at(0, 1, 1)) * w.x;
    let e = a + (b - a) * w.y;
    let f = c + (d - c) * w.y;
    e + (f - e) * w.z
}
impl Moss {
    pub fn validate(&self) -> Result<()> {
        if let Some(g) = &self.granules {
            g.validate()?;
        }
        if let Some(t) = &self.tufts {
            t.validate()?;
        }
        if ![
            self.coverage,
            self.fragmentation,
            self.edge_softness,
            self.thickness_m,
            self.micro_height_m,
            self.leaflet_contrast,
            self.roughness,
        ]
        .iter()
        .all(|v| v.is_finite())
            || !(0. ..=1.).contains(&self.coverage)
            || !(0. ..=1.).contains(&self.fragmentation)
            || !(0.001..=0.3).contains(&self.edge_softness)
            || !(0. ..=10000.).contains(&self.thickness_m)
            || !(0. ..=0.25).contains(&self.micro_height_m)
            || !(0. ..=1.).contains(&self.leaflet_contrast)
            || !(0.2..=1.).contains(&self.roughness)
            || [self.patch_size_m, self.relief_scale_m, self.micro_scale_m]
                .iter()
                .any(|v| !v.is_finite() || !(0.001..=10000.).contains(v))
            || self
                .dark
                .iter()
                .chain(&self.light)
                .any(|v| !v.is_finite() || !(0. ..=2.).contains(v))
        {
            return Err(invalid(
                "Moss requires coverage/fragmentation0..1, finite positive scales, softness0.001..0.3, valid channels and finite nonnegative relief",
            ));
        }
        Ok(())
    }
    pub(crate) fn patch_density(&self, p: Vec3) -> f32 {
        let mut q = p / self.patch_size_m;
        if self.fragmentation > 0. {
            let low = q * 0.6;
            q += (Vec3::new(
                noise(low, self.seed.wrapping_add(11)),
                noise(low, self.seed.wrapping_add(23)),
                noise(low, self.seed.wrapping_add(37)),
            ) - Vec3::splat(0.5))
                * (self.fragmentation * 0.9);
        }
        let a = noise(q, self.seed);
        let b = noise(q * 2., self.seed.wrapping_add(53));
        a + (b - a) * (0.4 * self.fragmentation)
    }
    fn mask(&self, p: Vec3, footprint: f32) -> f32 {
        if self.coverage == 0. {
            return 0.;
        }
        if self.coverage == 1. {
            return 1.;
        }
        let mut q = p / self.patch_size_m;
        if self.fragmentation > 0. {
            let low = q * 0.6;
            q += (Vec3::new(
                noise(low, self.seed.wrapping_add(11)),
                noise(low, self.seed.wrapping_add(23)),
                noise(low, self.seed.wrapping_add(37)),
            ) - Vec3::splat(0.5))
                * (self.fragmentation * 0.9);
        }
        let a = noise(q, self.seed);
        let b = noise(q * 2., self.seed.wrapping_add(53));
        let density = a + (b - a) * (0.4 * self.fragmentation);
        let score = smooth(0.15, 0.85, density);
        let edge = self.edge_softness + (footprint / self.patch_size_m).min(0.3);
        let threshold = (1. + edge) - (1. + 2. * edge) * self.coverage;
        smooth(threshold - edge, threshold + edge, score)
    }
    fn lump(&self, p: Vec3) -> f32 {
        let q = p / self.relief_scale_m;
        0.65 * noise(q, self.seed.wrapping_add(101))
            + 0.35 * noise(q * 2., self.seed.wrapping_add(173))
    }
    pub fn offset(&self, p: Vec3) -> f32 {
        if self.coverage == 0. || self.thickness_m == 0. {
            return 0.;
        }
        self.mask(p, 0.) * self.thickness_m * (0.3 + 0.7 * self.lump(p))
    }
    pub fn sample(&self, p: Vec3, footprint: f32) -> Fields {
        let mask = self.mask(p, footprint);
        if mask == 0. {
            return Fields {
                mask: 0.,
                offset_m: 0.,
                micro: 0.5,
                variation: 0.5,
                height_m: 0.,
            };
        }
        let lump = self.lump(p);
        let raw = noise(p / self.micro_scale_m, self.seed.wrapping_add(307));
        let grain = 1. - (2. * raw - 1.).abs();
        let fade = 1. - smooth(0.35, 0.8, footprint / self.micro_scale_m);
        let micro = 0.5 + (grain - 0.5) * fade;
        let mut variation = (0.2 + 0.55 * micro + 0.25 * lump).clamp(0., 1.);
        if self.leaflet_contrast > 0. {
            // Each randomly oriented ellipsoid stays inside its 3D cell, so
            // neighbouring motifs join the background without chart seams.
            let q = p / self.micro_scale_m;
            let cell = q.floor().as_ivec3().to_array();
            let r = Vec3::new(
                hash(cell, self.seed.wrapping_add(401)),
                hash(cell, self.seed.wrapping_add(409)),
                hash(cell, self.seed.wrapping_add(419)),
            ) * 2.
                - Vec3::ONE;
            let axis = (r + Vec3::new(0.003, 0.007, 0.011)).normalize();
            let reference = if axis.z.abs() < 0.8 { Vec3::Z } else { Vec3::Y };
            let across = axis.cross(reference).normalize();
            let normal = axis.cross(across);
            let local = q - q.floor() - Vec3::splat(0.5) - r * 0.025;
            let leaf = Vec3::new(
                local.dot(axis) / 0.4,
                local.dot(across) / 0.16,
                local.dot(normal) / 0.27,
            );
            let aa = (footprint / self.micro_scale_m).min(0.1);
            let shape = 1. - smooth(0.65 - aa, 1. + aa, leaf.length());
            let pigment = (0.56 + 0.32 * hash(cell, self.seed.wrapping_add(431)) + 0.08 * leaf.x)
                .clamp(0., 1.);
            let background = 0.18 + 0.15 * micro + 0.2 * lump;
            let detail = background + (pigment - background) * shape;
            let visible = 1. - smooth(0.25, 0.8, footprint / self.micro_scale_m);
            variation += (detail - variation) * self.leaflet_contrast * visible;
        }
        let mut height_m = (micro - 0.5) * self.micro_height_m;
        if let Some(g) = &self.granules {
            let (delta, dark, height) = g.sample(p, footprint, self.seed);
            variation = (variation + delta).clamp(0., 1.) * (1. - dark);
            height_m += height;
        }
        Fields {
            mask,
            offset_m: mask * self.thickness_m * (0.3 + 0.7 * lump),
            micro,
            variation,
            height_m,
        }
    }
    pub fn height_span_m(&self) -> f32 {
        self.micro_height_m + self.granules.as_ref().map_or(0., |g| g.height_m)
    }
    pub fn geometry_eq(a: Option<&Self>, b: Option<&Self>) -> bool {
        let active = |m: &&Self| m.coverage > 0. && (m.thickness_m > 0. || m.tufts.is_some());
        match (a.filter(active), b.filter(active)) {
            (None, None) => true,
            (Some(a), Some(b)) => {
                a.seed == b.seed
                    && a.coverage == b.coverage
                    && a.patch_size_m == b.patch_size_m
                    && a.fragmentation == b.fragmentation
                    && a.edge_softness == b.edge_softness
                    && a.thickness_m == b.thickness_m
                    && a.relief_scale_m == b.relief_scale_m
                    && a.tufts == b.tufts
            }
            _ => false,
        }
    }
    pub fn packed(&self) -> [[f32; 4]; WORDS] {
        [
            [
                self.coverage,
                self.patch_size_m,
                (self.seed & 65535) as f32,
                (self.seed >> 16) as f32,
            ],
            [
                self.fragmentation,
                self.edge_softness,
                self.thickness_m,
                self.relief_scale_m,
            ],
            [
                self.micro_scale_m,
                self.micro_height_m,
                self.roughness,
                self.leaflet_contrast,
            ],
            [
                self.dark[0],
                self.dark[1],
                self.dark[2],
                self.granules.as_ref().map_or(0., |g| g.dark_strength),
            ],
            [self.light[0], self.light[1], self.light[2], 0.],
            self.granules.as_ref().map_or([0.; 4], |g| {
                [g.scale_m, g.height_m, g.color_variation, g.dark_fraction]
            }),
        ]
    }
    pub(crate) fn required_scene_version(&self) -> u32 {
        if self.granules.is_some() {
            GRANULES_SCENE_VERSION
        } else if self.tufts.is_some() {
            TUFTS_SCENE_VERSION
        } else if self.leaflet_contrast > 0. {
            LEAFLETS_SCENE_VERSION
        } else {
            SCENE_VERSION
        }
    }
}

/// Source geometry changes once per requested bake, not per frame. Shared rest
/// positions use a common outward direction to avoid opening duplicated seams.
pub(crate) fn displace(
    positions: &[[f32; 3]],
    triangles: &[[u32; 3]],
    moss: &Moss,
    surface_normals: &[Vec3],
) -> Result<Vec<[f32; 3]>> {
    let scale = moss
        .patch_size_m
        .min(moss.relief_scale_m)
        .min(moss.micro_scale_m);
    if positions
        .iter()
        .any(|p| Vec3::from(*p).abs().max_element() / scale > 1e9)
    {
        return Err(invalid("Moss scale is below source-coordinate precision"));
    }
    let mut normals = vec![Vec3::ZERO; positions.len()];
    crate::mesh_normals::accumulate(triangles, positions, &mut normals);
    fn key(p: [f32; 3]) -> [u32; 3] {
        p.map(|v| if v == 0. { 0 } else { v.to_bits() })
    }
    let mut shared = std::collections::HashMap::<[u32; 3], Vec3>::with_capacity(positions.len());
    for (&p, &n) in positions.iter().zip(&normals) {
        *shared.entry(key(p)).or_default() += n;
    }
    // Analytic normals of the procedural skin take priority over triangle
    // averages. Sliver triangles can otherwise make a smooth coating fold.
    for (&p, &n) in positions.iter().zip(surface_normals) {
        if n != Vec3::ZERO {
            shared.insert(key(p), n);
        }
    }
    let out: Vec<_> = positions
        .iter()
        .map(|&p| {
            let point = Vec3::from(p);
            let n = shared[&key(p)].normalize_or_zero();
            let result = point + n * moss.offset(point);
            if !result.is_finite() || result.abs().max_element() > 10000. {
                Err(invalid("Moss relief exceeds the finite geometry domain"))
            } else {
                Ok(result.to_array())
            }
        })
        .collect::<Result<_>>()?;
    for (face, t) in triangles.iter().enumerate() {
        let a = t.map(|i| Vec3::from(positions[i as usize]).as_dvec3());
        let b = t.map(|i| Vec3::from(out[i as usize]).as_dvec3());
        let before = (a[1] - a[0]).cross(a[2] - a[0]);
        let after = (b[1] - b[0]).cross(b[2] - b[0]);
        if before.length_squared() > 1e-18
            && (after.length_squared() < 1e-18 || before.dot(after) <= 0.)
        {
            return Err(invalid(format!(
                "Moss relief would invert/collapse face {face} at vertices {t:?}; reduce thickness or refine the source"
            )));
        }
    }
    Ok(out)
}
