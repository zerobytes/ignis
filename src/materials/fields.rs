//! Ordered scalar DAG over a rest mesh. Vector channels are addressable by component.
use super::{
    adaptive::{Analysis, Settings},
    coating::{self, Rule},
    noise3::noise,
};
use crate::{
    meshes::Geometry,
    model::{Result, invalid},
};
use glam::Vec3;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::collections::BinaryHeap;
mod editor;
pub(crate) use editor::editor;
mod surface;
mod volume;
pub use surface::{Point, Surface};
pub use volume::{Pattern, Volume};

#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Ord, PartialOrd, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum Signal {
    Concavity,
    Convexity,
    Curvature,
    Thickness,
    ThicknessHit,
    Shelter,
    Dirt,
    Wear,
    Distortion,
    AreaRatio,
    ProjectionLoss,
    NormalX,
    NormalY,
    NormalZ,
    TangentX,
    TangentY,
    TangentZ,
    RelativeX,
    RelativeY,
    RelativeZ,
    Axis,
}
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Ord, PartialOrd, Serialize, Deserialize, JsonSchema,
)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
pub enum Node {
    Source {
        signal: Signal,
    },
    Input {
        channel: u8,
        default_milli: i16,
    },
    Noise {
        scale_mm: u16,
        seed: u32,
    },
    Add {
        a: u8,
        b: u8,
    },
    Subtract {
        a: u8,
        b: u8,
    },
    Multiply {
        a: u8,
        b: u8,
    },
    Min {
        a: u8,
        b: u8,
    },
    Max {
        a: u8,
        b: u8,
    },
    Invert {
        a: u8,
    },
    Power {
        a: u8,
        percent: u16,
    },
    Normalize {
        a: u8,
    },
    Ramp {
        a: u8,
        low_milli: i16,
        high_milli: i16,
    },
    Curve {
        a: u8,
        points: [u8; 5],
    },
    Diffuse {
        a: u8,
        passes: u8,
    },
    Gradient {
        a: u8,
    },
    Distance {
        a: u8,
        threshold: u8,
        radius_mm: u16,
    },
    Spread {
        a: u8,
        radius_mm: u16,
    },
    Dilate {
        a: u8,
        passes: u8,
    },
    Erode {
        a: u8,
        passes: u8,
    },
}
#[derive(
    Debug, Default, Clone, PartialEq, Eq, Ord, PartialOrd, Serialize, Deserialize, JsonSchema,
)]
#[serde(default, deny_unknown_fields)]
pub struct Graph {
    pub nodes: Vec<Node>,
    pub dirt: Option<u8>,
    pub wear: Option<u8>,
    pub stretch: Option<u8>,
    pub coatings: [Option<u8>; 2],
    pub preview: Option<u8>,
    pub volume: Option<Volume>,
    /// Use explicit source-space coordinates shared by fragments.
    pub source_domain: bool,
}
pub struct Evaluation {
    pub values: Vec<Vec<f32>>,
    pub masks: Vec<[f32; 3]>,
    pub scores: Vec<[f32; 2]>,
}
type Links = Vec<Vec<(usize, f32)>>;
pub(super) fn links(g: &Geometry) -> Links {
    let mut links = vec![vec![]; g.positions.len()];
    for t in &g.triangles {
        for j in 0..3 {
            let i = t[j] as usize;
            let k = t[(j + 1) % 3] as usize;
            let d = Vec3::from(g.positions[i]).distance(Vec3::from(g.positions[k]));
            links[i].push((k, d));
            links[k].push((i, d));
        }
    }
    for row in &mut links {
        row.sort_unstable_by_key(|e| e.0);
        row.dedup_by_key(|e| e.0);
    }
    links
}
pub(super) fn spread(mut v: Vec<f32>, edges: &Links, mm: u16) -> Vec<f32> {
    let mut heap = BinaryHeap::new();
    for (i, x) in v.iter_mut().enumerate() {
        *x = x.clamp(0., 1.);
        if *x > 0. {
            heap.push((x.to_bits(), i));
        }
    }
    while let Some((bits, i)) = heap.pop() {
        let x = f32::from_bits(bits);
        if x < v[i] {
            continue;
        }
        for &(k, d) in &edges[i] {
            let next = x - d * 1000. / mm as f32;
            if next > v[k] {
                v[k] = next;
                heap.push((next.to_bits(), k));
            }
        }
    }
    v
}
impl Graph {
    /// Regional deposits near sheltered folds. The first coating is optional.
    pub fn deposits() -> Self {
        use Node::*;
        Self {
            nodes: vec![
                Source {
                    signal: Signal::Concavity,
                },
                Source {
                    signal: Signal::Shelter,
                },
                Add { a: 0, b: 1 },
                Source {
                    signal: Signal::Convexity,
                },
                Subtract { a: 2, b: 3 },
                Spread {
                    a: 4,
                    radius_mm: 245,
                },
                Diffuse { a: 5, passes: 4 },
                Max { a: 5, b: 6 },
                Noise {
                    scale_mm: 900,
                    seed: 73,
                },
                Ramp {
                    a: 8,
                    low_milli: 60,
                    high_milli: 530,
                },
                Multiply { a: 7, b: 9 },
            ],
            dirt: Some(6),
            coatings: [Some(10), None],
            ..Default::default()
        }
    }
    pub fn validate(&self) -> Result<()> {
        use Node::*;
        let n = self.nodes.len();
        if n > 32
            || [
                self.preview,
                self.dirt,
                self.wear,
                self.stretch,
                self.coatings[0],
                self.coatings[1],
            ]
            .into_iter()
            .flatten()
            .any(|i| i as usize >= n)
        {
            return Err(invalid(
                "Fields require <=32 nodes and valid output indices",
            ));
        }
        if let Some(v) = self.volume {
            v.validate()?;
        }
        let mut work = 0;
        for (i, &node) in self.nodes.iter().enumerate() {
            let prior = |a: u8| (a as usize) < i;
            let ok = match node {
                Source { .. } | Input { .. } => true,
                Noise { scale_mm, .. } => scale_mm > 0,
                Add { a, b }
                | Subtract { a, b }
                | Multiply { a, b }
                | Min { a, b }
                | Max { a, b } => prior(a) && prior(b),
                Ramp {
                    a,
                    low_milli,
                    high_milli,
                } => prior(a) && low_milli < high_milli,
                Power { a, percent } => prior(a) && (1..=1000).contains(&percent),
                Curve { a, points } => prior(a) && points.iter().all(|&p| p <= 100),
                Diffuse { a, passes } | Dilate { a, passes } | Erode { a, passes } => {
                    work += passes as usize;
                    prior(a) && passes > 0
                }
                Distance {
                    a,
                    threshold,
                    radius_mm,
                } => {
                    work += 8;
                    prior(a) && threshold <= 100 && radius_mm > 0
                }
                Spread { a, radius_mm } => {
                    work += 8;
                    prior(a) && radius_mm > 0
                }
                Normalize { a } | Invert { a } | Gradient { a } => prior(a),
            };
            if !ok || work > 64 {
                return Err(invalid(
                    "Field nodes require earlier inputs, valid ranges and <=64 neighbourhood passes",
                ));
            }
        }
        Ok(())
    }
    pub(crate) fn check_mesh(&self, g: &Geometry) -> Result<()> {
        if self.source_domain && g.material_coordinates.is_none() {
            return Err(invalid("Source domain requires material coordinates"));
        }
        if self.nodes.len().saturating_mul(g.positions.len()) > 32 * 1024 * 1024 {
            return Err(invalid("Field graph exceeds 32M scalar samples"));
        }
        Ok(())
    }
    pub fn coordinates<'a>(&self, g: &'a Geometry) -> &'a [[f32; 3]] {
        if self.source_domain
            && let Some(p) = &g.material_coordinates
        {
            return p;
        }
        &g.positions
    }
    /// External channels are indexed in mesh vertex order. Absent channels use authored defaults.
    pub fn evaluate(&self, g: &Geometry, cfg: Settings, inputs: &[&[f32]]) -> Result<Evaluation> {
        Surface::new(g, self, cfg)?.evaluate(inputs)
    }
    pub(crate) fn resolve(
        &self,
        g: &Geometry,
        analysis: &Analysis,
        cfg: Settings,
        mut rules: [Option<Rule>; 2],
        inputs: &[&[f32]],
    ) -> Evaluation {
        use Node::*;
        use Signal::*;
        let p = self.coordinates(g);
        let (lo, hi) = p.iter().map(|&p| Vec3::from(p)).fold(
            (Vec3::splat(f32::INFINITY), Vec3::splat(f32::NEG_INFINITY)),
            |(l, h), p| (l.min(p), h.max(p)),
        );
        let size = (hi - lo).max(Vec3::splat(1e-8));
        let adj = std::cell::OnceCell::new();
        let edges = || adj.get_or_init(|| links(g));
        let mut values: Vec<Vec<f32>> = vec![];
        for &node in &self.nodes {
            let get = |a: u8| &values[a as usize];
            let mut v: Vec<f32> = match node {
                Source { signal } => analysis
                    .vertices
                    .iter()
                    .enumerate()
                    .map(|(i, v)| {
                        let pos = Vec3::from(p[i]);
                        match signal {
                            Concavity => v.concavity,
                            Convexity => v.convexity,
                            Curvature => v.curvature_per_m,
                            Thickness => v.thickness_m.unwrap_or_default(),
                            ThicknessHit => v.thickness_m.is_some() as u8 as f32,
                            Shelter => v.shelter,
                            Dirt => v.dirt,
                            Wear => v.wear,
                            Distortion => v.distortion,
                            AreaRatio => v.area_ratio,
                            ProjectionLoss => v.projected_area_loss,
                            NormalX => v.normal[0],
                            NormalY => v.normal[1],
                            NormalZ => v.normal[2],
                            TangentX => v.tangent[0],
                            TangentY => v.tangent[1],
                            TangentZ => v.tangent[2],
                            RelativeX => (pos.x - lo.x) / size.x,
                            RelativeY => (pos.y - lo.y) / size.y,
                            RelativeZ => (pos.z - lo.z) / size.z,
                            Axis => (analysis.frame * pos).x,
                        }
                    })
                    .collect(),
                Input {
                    channel,
                    default_milli,
                } => inputs.get(channel as usize).map_or_else(
                    || vec![default_milli as f32 * 0.001; p.len()],
                    |x| x.to_vec(),
                ),
                Noise { scale_mm, seed } => p
                    .iter()
                    .map(|&p| noise(Vec3::from(p) * (1000. / scale_mm as f32), seed))
                    .collect(),
                Add { a, b }
                | Subtract { a, b }
                | Multiply { a, b }
                | Min { a, b }
                | Max { a, b } => get(a)
                    .iter()
                    .zip(get(b))
                    .map(|(&x, &y)| match node {
                        Add { .. } => x + y,
                        Subtract { .. } => x - y,
                        Multiply { .. } => x * y,
                        Min { .. } => x.min(y),
                        _ => x.max(y),
                    })
                    .collect(),
                Normalize { a } => {
                    let lo = get(a).iter().copied().fold(f32::INFINITY, f32::min);
                    let hi = get(a).iter().copied().fold(f32::NEG_INFINITY, f32::max);
                    get(a)
                        .iter()
                        .map(|x| (x - lo) / (hi - lo).max(1e-12))
                        .collect()
                }
                Invert { a } => get(a).iter().map(|x| 1. - x).collect(),
                Power { a, percent } => get(a)
                    .iter()
                    .map(|x| x.max(0.).powf(percent as f32 * 0.01))
                    .collect(),
                Ramp {
                    a,
                    low_milli,
                    high_milli,
                } => get(a)
                    .iter()
                    .map(|x| {
                        let t = ((x * 1000. - low_milli as f32)
                            / (high_milli as f32 - low_milli as f32))
                            .clamp(0., 1.);
                        t * t * (3. - 2. * t)
                    })
                    .collect(),
                Curve { a, points } => get(a)
                    .iter()
                    .map(|x| {
                        let t = x.clamp(0., 1.) * 4.;
                        let i = (t as usize).min(3);
                        (points[i] as f32
                            + (points[i + 1] as f32 - points[i] as f32) * (t - i as f32))
                            * 0.01
                    })
                    .collect(),
                Spread { a, radius_mm } => spread(get(a).clone(), edges(), radius_mm),
                Distance {
                    a,
                    threshold,
                    radius_mm,
                } => spread(
                    get(a)
                        .iter()
                        .map(|&x| (x >= threshold as f32 * 0.01) as u8 as f32)
                        .collect(),
                    edges(),
                    radius_mm,
                )
                .into_iter()
                .map(|x| (1. - x) * radius_mm as f32 * 0.001)
                .collect(),
                Gradient { a } => gradients(g, get(a)).iter().map(|x| x.length()).collect(),
                Diffuse { a, passes } | Dilate { a, passes } | Erode { a, passes } => {
                    let mut old = get(a).clone();
                    let mut next = old.clone();
                    for _ in 0..passes {
                        for (i, row) in edges().iter().enumerate() {
                            next[i] = match node {
                                Dilate { .. } => {
                                    row.iter().fold(old[i], |x, &(j, _)| x.max(old[j]))
                                }
                                Erode { .. } => row.iter().fold(old[i], |x, &(j, _)| x.min(old[j])),
                                _ => {
                                    let mut sum = 0.;
                                    let mut w = 0.;
                                    for &(j, d) in row {
                                        let k = 1. / d.max(1e-6);
                                        sum += k * old[j];
                                        w += k;
                                    }
                                    if w > 0. {
                                        (old[i] + sum / w) * 0.5
                                    } else {
                                        old[i]
                                    }
                                }
                            }
                        }
                        std::mem::swap(&mut old, &mut next);
                    }
                    old
                }
            };
            for x in &mut v {
                *x = if x.is_nan() { 0. } else { x.clamp(-1e30, 1e30) };
            }
            values.push(v);
        }
        for (i, r) in rules.iter_mut().enumerate() {
            if self.coatings[i].is_some() {
                *r = None;
            }
        }
        let mut scores = if rules.iter().any(Option::is_some) {
            coating::scores(g, &analysis.vertices, rules)
        } else {
            vec![[0.; 2]; p.len()]
        };
        let masks = analysis
            .vertices
            .iter()
            .enumerate()
            .map(|(i, v)| {
                let mut m = v.masks(cfg);
                for (dst, id) in m.iter_mut().chain(scores[i].iter_mut()).zip([
                    self.dirt,
                    self.wear,
                    self.stretch,
                    self.coatings[0],
                    self.coatings[1],
                ]) {
                    if let Some(j) = id {
                        *dst = values[j as usize][i].clamp(0., 1.);
                    }
                }
                if let Some(j) = self.preview {
                    m[0] = values[j as usize][i].clamp(0., 1.);
                }
                m
            })
            .collect();
        Evaluation {
            values,
            masks,
            scores,
        }
    }
}
/// Area-weighted tangent gradient of a piecewise linear scalar field.
fn gradients(g: &Geometry, x: &[f32]) -> Vec<Vec3> {
    let mut out = vec![Vec3::ZERO; x.len()];
    let mut area = vec![0.; x.len()];
    for t in &g.triangles {
        let [i, j, k] = t.map(|i| i as usize);
        let [a, b, c] = [i, j, k].map(|i| Vec3::from(g.positions[i]));
        let n = (b - a).cross(c - a);
        let w = n.length();
        if w <= 1e-12 {
            continue;
        }
        let slope = n
            .normalize()
            .cross((c - a) * (x[j] - x[i]) - (b - a) * (x[k] - x[i]))
            * -1.;
        for l in [i, j, k] {
            out[l] += slope;
            area[l] += w;
        }
    }
    for (s, w) in out.iter_mut().zip(area) {
        *s /= w.max(1e-12);
    }
    out
}
