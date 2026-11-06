//! Independent metric charts. Blend evaluated samples, never their coordinates.
use super::recipe::{Procedural, Sample};
use crate::model::{Result, invalid};
use glam::Vec3;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::sync::OnceLock;

pub const SCENE_VERSION: u32 = 124;
pub const MAX_SEGMENTS: usize = 131_072;
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct Evolution {
    pub maturity_years: f32,
    pub young_color: [f32; 3],
    pub mature_color: [f32; 3],
    pub young_height: f32,
    pub mature_height: f32,
    pub young_roughness: f32,
    pub mature_roughness: f32,
    pub wetness: f32,
    pub growth_response: f32,
}
impl Default for Evolution {
    fn default() -> Self {
        Self {
            maturity_years: 25.,
            young_color: [1.25, 1.15, 1.05],
            mature_color: [1.; 3],
            young_height: 0.15,
            mature_height: 1.,
            young_roughness: 0.65,
            mature_roughness: 0.95,
            wetness: 0.,
            growth_response: 0.1,
        }
    }
}
impl Evolution {
    pub fn validate(&self) -> Result<()> {
        let e = self;
        if !e.maturity_years.is_finite()
            || e.maturity_years <= 0.
            || e.young_color
                .iter()
                .chain(&e.mature_color)
                .any(|v| !v.is_finite() || !(0. ..=2.).contains(v))
            || [e.young_height, e.mature_height, e.growth_response]
                .iter()
                .any(|v| !v.is_finite() || !(0. ..=2.).contains(v))
            || [e.young_roughness, e.mature_roughness]
                .iter()
                .any(|v| !v.is_finite() || !(0.2..=1.).contains(v))
            || !e.wetness.is_finite()
            || !(0. ..=1.).contains(&e.wetness)
        {
            return Err(invalid("Invalid surface evolution parameters"));
        }
        Ok(())
    }
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Segment {
    pub organ: String,
    pub group: u32,
    pub a: [f32; 3],
    pub b: [f32; 3],
    pub normal: [f32; 3],
    pub radii: [f32; 2],
    pub arc: [f32; 2],
    pub age: [f32; 2],
    pub surface_age: [f32; 2],
    pub growth: [f32; 2],
}
#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Domain {
    pub segments: Vec<Segment>,
    pub blend_m: f32,
    pub evolution: Evolution,
    #[serde(default)]
    pub diagnostic: bool,
    #[serde(skip)]
    index: OnceLock<Index>,
}
impl PartialEq for Domain {
    fn eq(&self, b: &Self) -> bool {
        self.segments == b.segments
            && self.blend_m == b.blend_m
            && self.evolution == b.evolution
            && self.diagnostic == b.diagnostic
    }
}
#[derive(Clone, Debug)]
struct Node {
    lo: Vec3,
    hi: Vec3,
    radius: f32,
    start: usize,
    count: usize,
    escape: usize,
}
#[derive(Clone, Debug)]
struct Index {
    order: Vec<usize>,
    nodes: Vec<Node>,
}
#[derive(Clone, Copy, Debug)]
pub struct Hit {
    pub segment: usize,
    pub distance: f32,
    pub t: f32,
}
impl Domain {
    pub fn new(
        segments: Vec<Segment>,
        blend_m: f32,
        evolution: Evolution,
        diagnostic: bool,
    ) -> Self {
        Self {
            segments,
            blend_m,
            evolution,
            diagnostic,
            index: OnceLock::new(),
        }
    }
    pub fn validate(&self) -> Result<()> {
        self.evolution.validate()?;
        if self.segments.is_empty()
            || self.segments.len() > MAX_SEGMENTS
            || !self.blend_m.is_finite()
            || self.blend_m <= 0.
        {
            return Err(invalid("Invalid anatomical surface domain/budget"));
        }
        for s in &self.segments {
            let ab = Vec3::from(s.b) - Vec3::from(s.a);
            let n = Vec3::from(s.normal);
            if s.organ.is_empty()
                || s.organ.len() > 512
                || s.group > 16_000_000
                || s.a
                    .iter()
                    .chain(&s.b)
                    .chain(&s.normal)
                    .any(|v| !v.is_finite() || v.abs() > 1e8)
                || ab.length_squared() < 1e-12
                || (n.length_squared() - 1.).abs() > 0.001
                || ab.normalize().dot(n).abs() > 0.001
                || s.radii
                    .iter()
                    .any(|v| !v.is_finite() || *v < 0. || *v > 1e8)
                || s.radii[0].max(s.radii[1]) <= 0.
                || s.arc
                    .iter()
                    .chain(&s.age)
                    .chain(&s.surface_age)
                    .chain(&s.growth)
                    .any(|v| !v.is_finite() || v.abs() > 1e8)
                || s.arc[1] == s.arc[0]
            {
                return Err(invalid(format!(
                    "Invalid anatomical guide {}: length={}, normal={}, perpendicular={}, radii={:?}, arc={:?}",
                    s.organ,
                    ab.length(),
                    n.length(),
                    ab.normalize().dot(n),
                    s.radii,
                    s.arc
                )));
            }
        }
        Ok(())
    }
    fn index(&self) -> &Index {
        self.index.get_or_init(|| {
            let mut i = Index {
                order: (0..self.segments.len()).collect(),
                nodes: vec![],
            };
            i.build(&self.segments, 0, self.segments.len());
            i
        })
    }
    pub fn hits(&self, p: Vec3) -> Vec<Hit> {
        let index = self.index();
        let mut hits: Vec<Hit> = vec![];
        let mut best = f32::INFINITY;
        let mut at = 0;
        while at < index.nodes.len() {
            let n = &index.nodes[at];
            let bound = (n.lo - p).max(p - n.hi).max(Vec3::ZERO).length() - n.radius;
            if bound > best + 4. * self.blend_m {
                at = n.escape;
                continue;
            }
            for &i in &index.order[n.start..n.start + n.count] {
                let s = &self.segments[i];
                let a = Vec3::from(s.a);
                let ab = Vec3::from(s.b) - a;
                let t = ((p - a).dot(ab) / ab.length_squared()).clamp(0., 1.);
                let d = (p - a - ab * t).length() - (s.radii[0] + (s.radii[1] - s.radii[0]) * t);
                best = best.min(d);
                let h = Hit {
                    segment: i,
                    distance: d,
                    t,
                };
                if let Some(old) = hits
                    .iter_mut()
                    .find(|h| self.segments[h.segment].group == s.group)
                {
                    if d < old.distance {
                        *old = h;
                    }
                } else {
                    hits.push(h);
                }
                hits.sort_by(|a, b| {
                    a.distance
                        .total_cmp(&b.distance)
                        .then(a.segment.cmp(&b.segment))
                });
                hits.truncate(3);
            }
            at += 1;
        }
        hits
    }
    pub fn sample(&self, material: &Procedural, p: Vec3, footprint: f32) -> Sample {
        let hits = self.hits(p);
        self.sample_hits(material, p, footprint, &hits)
    }
    pub fn sample_hits(
        &self,
        material: &Procedural,
        p: Vec3,
        footprint: f32,
        hits: &[Hit],
    ) -> Sample {
        let mut total = 0.;
        let mut out = Sample {
            color_roughness: [0.; 4],
            response: [0.; 4],
            emission: [0.; 4],
        };
        for h in hits {
            let s = &self.segments[h.segment];
            let a = Vec3::from(s.a);
            let delta = p - a;
            let tangent = (Vec3::from(s.b) - a).normalize();
            let n = Vec3::from(s.normal);
            let b = tangent.cross(n);
            let q = [delta.dot(n), delta.dot(b)];
            let w = q[1].powi(4) / (q[0].powi(4) + q[1].powi(4)).max(1e-16);
            let v = s.arc[0]
                + delta.dot(tangent) * (s.arc[1] - s.arc[0]) / (Vec3::from(s.b) - a).length();
            let tile = material.recipe.tile_size;
            let mut sample = material
                .sample([q[0] / tile[0], v / tile[1]], footprint)
                .mix(
                    material.sample([q[1] / tile[0], v / tile[1]], footprint),
                    1. - w,
                );
            if self.diagnostic {
                // Each projection is evaluated independently, even in the diagnostic.
                fn grid(u: f32, v: f32) -> f32 {
                    let a = ((u / 0.25).fract().abs() - 0.5).abs();
                    let b = ((v / 0.25).fract().abs() - 0.5).abs();
                    if a > 0.46 || b > 0.46 { 0.08 } else { 0.85 }
                }
                let g = grid(delta.dot(n), v) * w + grid(delta.dot(b), v) * (1. - w);
                sample = Sample {
                    color_roughness: [g, g, g, 0.9],
                    response: [0., 0.5, 1., 1.],
                    emission: [0.; 4],
                };
            } else {
                let e = &self.evolution;
                let age = (s.surface_age[0] + (s.surface_age[1] - s.surface_age[0]) * h.t).max(0.);
                let m = 1. - (-age / e.maturity_years).exp();
                let growth = (s.growth[0] + (s.growth[1] - s.growth[0]) * h.t).max(0.);
                let gain = e.young_height
                    + (e.mature_height - e.young_height) * m
                    + e.growth_response * growth / (1. + growth);
                for (i, c) in sample.color_roughness[..3].iter_mut().enumerate() {
                    *c *= (e.young_color[i] + (e.mature_color[i] - e.young_color[i]) * m)
                        * (1. - 0.35 * e.wetness);
                }
                sample.color_roughness[3] = (sample.color_roughness[3] - e.mature_roughness
                    + e.young_roughness
                    + (e.mature_roughness - e.young_roughness) * m
                    - 0.2 * e.wetness)
                    .clamp(0.2, 1.);
                sample.response[1] = (0.5 + (sample.response[1] - 0.5) * gain).clamp(0., 1.);
            }
            let weight = (-(h.distance - hits[0].distance) / self.blend_m).exp();
            total += weight;
            for i in 0..4 {
                out.color_roughness[i] += sample.color_roughness[i] * weight;
                out.response[i] += sample.response[i] * weight;
                out.emission[i] += sample.emission[i] * weight;
            }
        }
        if total > 0. {
            for i in 0..4 {
                out.color_roughness[i] /= total;
                out.response[i] /= total;
                out.emission[i] /= total;
            }
        }
        out
    }
    pub fn packed(&self) -> Vec<[f32; 4]> {
        let index = self.index();
        let e = &self.evolution;
        let mut data = vec![
            [
                index.nodes.len() as f32,
                self.segments.len() as f32,
                self.blend_m,
                u8::from(self.diagnostic) as f32,
            ],
            [
                e.young_color[0],
                e.young_color[1],
                e.young_color[2],
                e.young_height,
            ],
            [
                e.mature_color[0],
                e.mature_color[1],
                e.mature_color[2],
                e.mature_height,
            ],
            [
                e.maturity_years,
                e.young_roughness,
                e.mature_roughness,
                e.wetness,
            ],
            [e.growth_response, 0., 0., 0.],
        ];
        for n in &index.nodes {
            data.extend([
                [n.lo.x, n.lo.y, n.lo.z, n.escape as f32],
                [n.hi.x, n.hi.y, n.hi.z, n.radius],
                [n.start as f32, n.count as f32, 0., 0.],
            ]);
        }
        for &i in &index.order {
            let s = &self.segments[i];
            data.extend([
                [s.a[0], s.a[1], s.a[2], s.radii[0]],
                [s.b[0], s.b[1], s.b[2], s.radii[1]],
                [s.normal[0], s.normal[1], s.normal[2], s.group as f32],
                [s.arc[0], s.arc[1], s.growth[0], s.growth[1]],
                [s.age[0], s.age[1], s.surface_age[0], s.surface_age[1]],
            ]);
        }
        data
    }
    pub fn storage_words(&self) -> usize {
        5 + self.index().nodes.len() * 3 + self.segments.len() * 5
    }
}
impl Index {
    fn build(&mut self, segments: &[Segment], start: usize, end: usize) {
        let mut lo = Vec3::splat(f32::INFINITY);
        let mut hi = -lo;
        let mut radius: f32 = 0.;
        for &i in &self.order[start..end] {
            let s = &segments[i];
            lo = lo.min(Vec3::from(s.a)).min(Vec3::from(s.b));
            hi = hi.max(Vec3::from(s.a)).max(Vec3::from(s.b));
            radius = radius.max(s.radii[0].max(s.radii[1]));
        }
        let at = self.nodes.len();
        self.nodes.push(Node {
            lo,
            hi,
            radius,
            start,
            count: 0,
            escape: 0,
        });
        if end - start <= 8 {
            self.nodes[at].count = end - start;
        } else {
            let size = hi - lo;
            let axis = if size.x >= size.y && size.x >= size.z {
                0
            } else if size.y >= size.z {
                1
            } else {
                2
            };
            let mid = (start + end) / 2;
            self.order[start..end].sort_by(|&a, &b| {
                let a0 = segments[a].a[axis] + segments[a].b[axis];
                let b0 = segments[b].a[axis] + segments[b].b[axis];
                a0.total_cmp(&b0).then(a.cmp(&b))
            });
            self.build(segments, start, mid);
            self.build(segments, mid, end);
        }
        self.nodes[at].escape = self.nodes.len();
    }
}
