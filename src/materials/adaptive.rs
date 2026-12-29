//! Rest-space material analysis. All distances are asset-local meters.
use crate::meshes::{Asset, Geometry};
use glam::{DVec3, Vec3};
use rapier3d::{
    na::{Point3, Vector3},
    parry::{
        query::{Ray, RayCast},
        shape::TriMesh,
    },
};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema,
)]
#[serde(default, deny_unknown_fields)]
pub struct Settings {
    pub dirt: u8,
    pub wear: u8,
    pub thin_mm: u16,
    pub stretch: u8,
    pub align: bool,
}
impl Default for Settings {
    fn default() -> Self {
        Self {
            dirt: 85,
            wear: 80,
            thin_mm: 50,
            stretch: 80,
            align: true,
        }
    }
}

impl Settings {
    pub fn validate(self) -> crate::model::Result<()> {
        if self.dirt > 100 || self.wear > 100 || self.stretch > 100 || self.thin_mm == 0 {
            return Err(crate::model::invalid(
                "Adaptive percentages require 0..100 and thin_mm must be positive",
            ));
        }
        Ok(())
    }
}

#[derive(Default, Clone, Copy, Serialize)]
pub struct Vertex {
    pub normal: [f32; 3],
    pub tangent: [f32; 3],
    pub curvature_per_m: f32,
    pub concavity: f32,
    pub convexity: f32,
    pub thickness_m: Option<f32>,
    pub area_ratio: f32,
    pub distortion: f32,
    pub projected_area_loss: f32,
    pub shelter: f32,
    pub dirt: f32,
    pub wear: f32,
}
pub struct Analysis {
    pub vertices: Vec<Vertex>,
    pub frame: glam::Mat3,
}
#[derive(Default, Clone, Copy)]
struct Sum {
    normal: DVec3,
    shelter: f64,
    area: f64,
    mapped: f64,
    distortion: f64,
    projected: f64,
    thickness: f64,
    hits: f64,
    positive: f64,
    negative: f64,
    length: f64,
}

pub fn analyze(g: &Geometry, settings: Settings) -> crate::model::Result<Analysis> {
    analyze_surface(g, settings, true)
}

pub(crate) fn analyze_surface(
    g: &Geometry,
    settings: Settings,
    probe: bool,
) -> crate::model::Result<Analysis> {
    g.validate()?;
    settings.validate()?;
    let mut sums = vec![Sum::default(); g.positions.len()];
    let mesh = TriMesh::new(
        g.positions.iter().copied().map(Point3::from).collect(),
        g.triangles.clone(),
    )
    .ok();
    let mut tensor = [0.; 3];
    let mut edges = std::collections::HashMap::new();
    for tri in &g.triangles {
        let ids = tri.map(|i| i as usize);
        let [a, b, c] = ids.map(|i| Vec3::from(g.positions[i]).as_dvec3());
        let cross = (b - a).cross(c - a);
        let area = cross.length();
        if area == 0. {
            continue;
        }
        let n = cross / area;
        tensor[0] += n.x * n.x * area;
        tensor[1] += n.z * n.z * area;
        tensor[2] += n.x * n.z * area;
        // Singular values of the rest triangle -> authored chart differential.
        let (ratio, loss) = if let Some(chart) = &g.material_coordinates {
            let [p, q, r] = ids.map(|i| Vec3::from(chart[i]).as_dvec3());
            let x = b - a;
            let y = c - a;
            let u = (q - p) / x.length();
            let v = ((r - p) - u * y.dot(x.normalize())) * (x.length() / area);
            let ratio = u.cross(v).length();
            let trace = u.length_squared() + v.length_squared();
            let major =
                ((trace + (trace * trace - 4. * ratio * ratio).max(0.).sqrt()) * 0.5).sqrt();
            (
                ratio,
                1. - (ratio / major.max(1e-30))
                    .min(1. / major.max(1e-30))
                    .min(1.),
            )
        } else {
            (1., 0.)
        };
        let center = (a + b + c) / 3.;
        let epsilon = 4.
            * f32::EPSILON as f64
            * center
                .abs()
                .max_element()
                .max((b - a).length())
                .max((c - a).length());
        let ray = Ray::new(
            Point3::from((center - n * epsilon).as_vec3().to_array()),
            Vector3::from((-n).as_vec3().to_array()),
        );
        let hit = mesh
            .as_ref()
            .and_then(|m| m.cast_local_ray(&ray, f32::MAX, false))
            .filter(|d| d.is_finite() && *d > 0.);
        // Outward grazing rays measure local enclosure, independent of scene lights.
        let mut shelter = 0.;
        if probe && let Some(mesh) = &mesh {
            let origin = Point3::from((center + n * epsilon).as_vec3().to_array());
            let u = n.any_orthonormal_vector();
            let v = n.cross(u);
            for j in 0..8 {
                let (sn, cs) = (j as f64 * std::f64::consts::FRAC_PI_4).sin_cos();
                let dir = (u * cs + v * sn + n * 0.42).normalize();
                let ray = Ray::new(origin, Vector3::from(dir.as_vec3().to_array()));
                if let Some(d) = mesh.cast_local_ray(&ray, 0.75, false) {
                    shelter += (1. - d as f64 / 0.75).max(0.) / 8.;
                }
            }
        }
        for i in ids {
            let s = &mut sums[i];
            s.shelter += area * shelter;
            s.area += area;
            s.mapped += area * ratio;
            s.normal += cross;
            s.distortion += loss * area;
            if let Some(d) = hit {
                s.hits += area;
                s.thickness += area * (d as f64 + epsilon);
            }
        }
        for j in 0..3 {
            let i = ids[j];
            let k = ids[(j + 1) % 3];
            if let Some(other) = edges.remove(&(k, i)) {
                let edge =
                    Vec3::from(g.positions[k]).as_dvec3() - Vec3::from(g.positions[i]).as_dvec3();
                let angle = n.cross(other).dot(edge.normalize()).atan2(n.dot(other));
                for idx in [i, k] {
                    let s = &mut sums[idx];
                    s.length += edge.length();
                    s.positive += angle.max(0.) * edge.length();
                    s.negative += (-angle).max(0.) * edge.length();
                }
            } else {
                edges.insert((i, k), n);
            }
        }
    }
    drop(mesh);
    drop(edges);
    // Least exposed horizontal direction of the area-weighted normal tensor.
    let [xx, zz, xz] = tensor;
    let angle = if settings.align && (xx - zz).hypot(2. * xz) > 0.01 * (xx + zz) {
        0.5 * (-2. * xz).atan2(zz - xx)
    } else {
        0.
    };
    let frame = glam::Mat3::from_rotation_y(angle as f32);
    // Projected area per unit of surface for each metric plane is |n_i|.
    // Measure before sharpening, in the same rotated frame as the renderer.
    for tri in &g.triangles {
        let [a, b, c] = tri.map(|i| Vec3::from(g.positions[i as usize]).as_dvec3());
        let cross = (b - a).cross(c - a);
        let n = (frame.as_dmat3() * cross.normalize_or_zero()).abs();
        let w = n * n * n * n;
        let loss = (1. - w.dot(n) / w.element_sum().max(1e-30)).clamp(0., 1.);
        for &i in tri {
            sums[i as usize].projected += loss * cross.length();
        }
    }
    let axis = frame.transpose() * Vec3::X;
    let vertices = sums
        .into_iter()
        .map(|s| {
            if s.area == 0. {
                return Vertex::default();
            }
            let n = s.normal.normalize_or_zero().as_vec3();
            let tangent = (axis - axis.dot(n) * n)
                .try_normalize()
                .unwrap_or_else(|| n.cross(Vec3::Y).normalize_or_zero());
            let thickness_m = (s.hits > 0.).then(|| (s.thickness / s.hits) as f32);
            let thin = thickness_m.map_or(0., |d| {
                (1. - 1000. * d / settings.thin_mm.max(1) as f32).max(0.)
            });
            let bend = |v: f64| (v / s.length.max(1e-30) * 2.).min(1.) as f32;
            let concavity = bend(s.negative);
            let convexity = bend(s.positive);
            let dirt = (concavity + 0.45 * n.y.max(0.).powi(2) * (1. - convexity)).min(1.);
            let wear = (convexity * (1. + 0.4 * thin) + 0.2 * thin).min(1.);
            Vertex {
                normal: n.to_array(),
                shelter: (s.shelter / s.area) as f32,
                tangent: tangent.to_array(),
                curvature_per_m: ((s.positive - s.negative) * 1.5 / s.area).clamp(-1e30, 1e30)
                    as f32,
                concavity,
                convexity,
                thickness_m,
                area_ratio: (s.mapped / s.area).min(1e30) as f32,
                distortion: (s.distortion / s.area) as f32,
                projected_area_loss: (s.projected / s.area) as f32,
                dirt,
                wear,
            }
        })
        .collect();
    Ok(Analysis { vertices, frame })
}

impl Vertex {
    /// Effective dirt, wear and projection sharpening in shader order.
    pub fn masks(&self, cfg: Settings) -> [f32; 3] {
        [
            self.dirt * cfg.dirt as f32 * 0.01,
            self.wear * cfg.wear as f32 * 0.01,
            self.distortion.max(self.projected_area_loss) * cfg.stretch as f32 * 0.01,
        ]
    }
}

pub(crate) type ProjectionKey = (
    Settings,
    [Option<super::coating::Rule>; 2],
    Option<std::sync::Arc<super::fields::Graph>>,
);
pub(crate) struct Projection {
    pub frame: glam::Mat3,
    pub rest: Vec<[f32; 3]>,
    pub masks: Vec<[f32; 3]>,
}
impl Projection {
    pub fn new(a: &Asset) -> Option<Self> {
        let (mut cfg, rules, fields) = a.adaptation()?;
        if fields.as_ref().is_some_and(|g| g.source_domain) {
            cfg.align = false;
        }
        let analysis = analyze_surface(
            &a.geometry,
            cfg,
            fields.is_some() || rules.iter().flatten().any(|r| r.shelter != 0),
        )
        .expect("validated geometry");
        let rest = fields
            .as_ref()
            .map_or(a.geometry.positions.as_slice(), |g| {
                g.coordinates(&a.geometry)
            })
            .iter()
            .map(|p| (analysis.frame * Vec3::from(*p)).to_array())
            .collect();
        let masks = if let Some(graph) = fields {
            let result = graph.resolve(&a.geometry, &analysis, cfg, rules, &[]);
            if rules[0].is_some() || graph.coatings.iter().any(Option::is_some) {
                result
                    .masks
                    .into_iter()
                    .zip(result.scores)
                    .map(|(m, s)| super::coating::pack(m, s))
                    .collect()
            } else {
                result.masks
            }
        } else {
            let scores =
                rules[0].map(|_| super::coating::scores(&a.geometry, &analysis.vertices, rules));
            analysis
                .vertices
                .iter()
                .enumerate()
                .map(|(i, v)| {
                    let m = v.masks(cfg);
                    scores.as_ref().map_or(m, |s| super::coating::pack(m, s[i]))
                })
                .collect()
        };
        Some(Self {
            frame: analysis.frame,
            rest,
            masks,
        })
    }
}

/// Same channel response as the metric fragment path. Input is a filtered tile.
pub fn finish(mut sample: super::recipe::Sample, masks: [f32; 3]) -> super::recipe::Sample {
    let h = sample.response[1];
    let dirt = (masks[0] * (1.25 - 0.5 * h)).clamp(0., 1.);
    let wear = (masks[1] * (0.65 + 0.7 * h)).clamp(0., 1.);
    let mix = |a: f32, b: f32, t: f32| a + (b - a) * t;
    for (c, tint) in sample.color_roughness[..3]
        .iter_mut()
        .zip([0.39, 0.29, 0.20])
    {
        let tone = *c * mix(1., tint, dirt);
        *c = mix(tone, tone * 1.18 + 0.135, wear);
    }
    sample.color_roughness[3] = mix(mix(sample.color_roughness[3], 0.98, dirt), 0.28, wear);
    sample.response[1] = (h + 0.24 * dirt - 0.18 * wear).clamp(0., 1.);
    sample.response[3] *= 1. - 0.55 * dirt;
    sample
}
