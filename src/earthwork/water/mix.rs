//! Partial depths, in metres, travelling on the same faces as the carrier.
//! A film occupies the top of the column. Dissolved colour occupies the bulk.
use super::*;

use glam::Vec3;
use std::{collections::BTreeMap, sync::Arc};

pub const MAX_LIQUIDS: usize = 8;
pub const VERSION: u32 = 165;

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(default, deny_unknown_fields)]
pub struct Liquid {
    pub id: String,
    pub tags: Vec<String>,
    pub color: [f32; 3],
    pub density: f32,
    pub viscosity: f32,
    pub film: bool,
    pub diffusion: f32,
    pub tint: f32,
    pub threshold: f32,
    #[serde(skip_serializing_if = "no_columns")]
    pub columns: Arc<BTreeMap<String, String>>,
}
fn no_columns(c: &Arc<BTreeMap<String, String>>) -> bool {
    c.is_empty()
}
impl Default for Liquid {
    fn default() -> Self {
        Self {
            id: String::new(),
            tags: vec![],
            color: [1., 0., 0.],
            density: 1000.,
            viscosity: 1.,
            film: false,
            diffusion: 0.025,
            tint: 25.,
            threshold: 0.001,
            columns: Default::default(),
        }
    }
}
impl Liquid {
    pub(super) fn valid(&self, sites: &[Site]) -> bool {
        !self.id.trim().is_empty()
            && self.id.len() <= 80
            && self.tags.len() <= 16
            && self.tags.iter().all(|t| !t.is_empty() && t.len() <= 80)
            && self.color.iter().all(|v| (0.0..=1.).contains(v))
            && (1.0..=30000.).contains(&self.density)
            && (0.05..=100.).contains(&self.viscosity)
            && (0.0..=5.).contains(&self.diffusion)
            && (0.0..=10000.).contains(&self.tint)
            && (0.000001..=1.).contains(&self.threshold)
            && self
                .columns
                .keys()
                .all(|k| sites.iter().any(|s| s.id == *k))
    }
}
pub(crate) fn valid_columns(parts: &[Vec<f32>], depth: &[f32]) -> bool {
    parts.is_empty()
        || (parts
            .iter()
            .all(|v| v.len() == depth.len() && v.iter().all(|x| x.is_finite() && *x >= 0.))
            && depth
                .iter()
                .enumerate()
                .all(|(i, d)| parts.iter().map(|p| p[i]).sum::<f32>() <= *d * 1.00001))
}

// Preserve the f32 addition order: flow adds the carrier after summing
// component offsets, while mechanics and sampling start with the carrier.
#[inline]
fn column_properties<const FLOW: bool>(
    parts: &[Vec<f32>],
    c: usize,
    depth: f32,
    w: &Water,
) -> (f32, f32) {
    let mut density = w.medium.density;
    let mut viscosity = if FLOW { 0. } else { 1. };
    for (v, l) in parts.iter().zip(&w.liquids) {
        let f = v[c] / depth;
        if !FLOW {
            density += f * (l.density - w.medium.density);
        }
        viscosity += f * (l.viscosity - 1.);
    }
    if FLOW {
        viscosity += 1.;
    }
    (density.max(1.), viscosity.max(0.05))
}

#[inline]
pub(super) fn flow_viscosity(parts: &[Vec<f32>], c: usize, depth: f32, w: &Water) -> f32 {
    column_properties::<true>(parts, c, depth, w).1
}

impl Field {
    pub(crate) fn mixture_bytes(&self) -> usize {
        (self.parts.iter().map(Vec::capacity).sum::<usize>()
            + self.carrier.capacity()
            + self.buffer.capacity())
            * 4
    }

    // Return fractions of the parcel entering a tool, not depths on the source grid.
    pub(crate) fn fractions(&self, c: usize) -> [f32; MAX_LIQUIDS] {
        let mut out = [0.; MAX_LIQUIDS];
        if !self.parts.is_empty() && self.depth[c] > 0. {
            for (v, layer) in out.iter_mut().zip(&self.parts) {
                *v = layer[c] / self.depth[c];
            }
        }
        out
    }

    pub(crate) fn retain_fraction(&mut self, c: usize, fraction: f32) {
        for v in &mut self.parts {
            v[c] *= fraction;
        }
    }

    pub(crate) fn volumes(&self, area: f32) -> std::collections::BTreeMap<&str, f64> {
        self.ids
            .iter()
            .zip(&self.parts)
            .map(|(id, v)| {
                (
                    id.as_str(),
                    v.iter().copied().map(f64::from).sum::<f64>() * f64::from(area),
                )
            })
            .collect()
    }

    pub(crate) fn load_liquids(&mut self, values: &[Option<&str>]) -> Result<()> {
        let n = self.depth.len();
        let mut parts = vec![];
        for data in values {
            let layer = if let Some(data) = data {
                super::super::unpack(data, n)?
            } else {
                vec![0.; n]
            };
            parts.push(layer);
        }
        if !valid_columns(&parts, &self.depth) {
            return Err(invalid(
                "Liquid depths must be nonnegative and fit the water column",
            ));
        }
        self.parts = parts;
        Ok(())
    }
    pub(crate) fn properties(&self, c: usize, w: &Water) -> (f32, f32) {
        column_properties::<false>(&self.parts, c, self.depth[c].max(1e-8), w)
    }
    pub(crate) fn sample(&self, c: usize, w: &Water) -> serde_json::Value {
        let (density, viscosity) = self.properties(c, w);
        let components = self
            .parts
            .iter()
            .zip(&w.liquids)
            .filter(|(v, _)| v[c] > 0.)
            .map(|(v, l)| {
                serde_json::json!({
                    "id": l.id, "film": l.film, "depth_m": v[c],
                    "fraction": v[c] / self.depth[c].max(1e-8)
                })
            })
            .collect::<Vec<_>>();
        serde_json::json!({
            "density_kg_m3": density, "relative_viscosity": viscosity, "components": components
        })
    }
    pub(super) fn tint(&self, c: usize, w: &Water, mut base: Vec3, mut alpha: f32) -> (Vec3, f32) {
        for film in [false, true] {
            let mut total = 0.;
            let mut color = Vec3::ZERO;
            for (v, l) in self
                .parts
                .iter()
                .zip(&w.liquids)
                .filter(|(_, l)| l.film == film)
            {
                let weight = v[c] * l.tint;
                color += Vec3::from(l.color) * weight;
                total += weight;
            }
            if total > 0. {
                let opacity = 1. - (-total).exp();
                base = base.lerp(color / total, opacity);
                alpha += (1. - alpha) * opacity;
            }
        }
        (base, alpha)
    }
}
// A face transports its donor composition. Diffusion exchanges equal
// volumes across a wet face, limited by the smaller column and clean carrier.
pub(super) fn advance(g: &mut Grid, w: &Water, h: f32, ranges: &[(usize, usize, usize, usize)]) {
    let nx = g.nx;
    let nz = g.nz;
    let area = g.cell * g.cell;
    let field = &mut g.water;
    let n = field.depth.len();
    let mut available = std::mem::take(&mut field.carrier);
    available.resize(n, 0.);
    for &(x0, x1, z0, z1) in ranges {
        for z in z0..z1 {
            for x in x0..x1 {
                let c = x + nx * z;
                let remain = (1.
                    - field.flux[c].iter().sum::<f32>() * h / (area * field.depth[c].max(1e-8)))
                .clamp(0., 1.);
                available[c] = (field.depth[c] - field.parts.iter().map(|v| v[c]).sum::<f32>())
                    .max(0.)
                    * remain;
            }
        }
    }
    for (layer, l) in field.parts.iter_mut().zip(&w.liquids) {
        let amount = &mut field.buffer;
        amount.resize(n, 0.);
        let exchange = (l.diffusion * h / (area * l.viscosity)).min(0.2);
        for &(x0, x1, z0, z1) in ranges {
            for z in z0..z1 {
                for x in x0..x1 {
                    let c = x + nx * z;
                    if layer[c] == 0. {
                        continue;
                    }
                    let d = field.depth[c].max(1e-8);
                    let f = layer[c] / d;
                    let free =
                        (layer[c] - field.flux[c].iter().sum::<f32>() * h / area * f).max(0.);
                    for (a, valid, other) in [
                        (0, x + 1 < nx, c + 1),
                        (1, x > 0, c.wrapping_sub(1)),
                        (2, z + 1 < nz, c + nx),
                        (3, z > 0, c.wrapping_sub(nx)),
                    ] {
                        let out = field.flux[c][a] * h / area * f;
                        amount[c] -= out;
                        if valid {
                            amount[other] += out;
                            if exchange > 0. && field.depth[other] > WET && available[other] > 0. {
                                let gradient = if l.film {
                                    (layer[c] - layer[other]).max(0.)
                                } else {
                                    (f - layer[other] / field.depth[other]).max(0.)
                                        * d.min(field.depth[other])
                                };
                                let diff = (exchange * gradient)
                                    .min(available[other] * 0.25)
                                    .min(free * 0.2);
                                available[other] -= diff;
                                amount[c] -= diff;
                                amount[other] += diff;
                            }
                        }
                    }
                }
            }
        }
        for &(x0, x1, z0, z1) in ranges {
            for z in z0..z1 {
                for x in x0..x1 {
                    let c = x + nx * z;
                    if amount[c] != 0. {
                        let chunk = (z / CHUNK) * g.chunks_x + x / CHUNK;
                        field.changed[chunk] = true;
                        field.stale[chunk] = true;
                    }
                    layer[c] = (layer[c] + amount[c]).max(0.);
                    amount[c] = 0.;
                }
            }
        }
    }
    field.carrier = available;
}

/// Validate only the depth and component layers, without allocating flow buffers.
pub(crate) fn validate_site(site: &Site, water: &Water) -> Result<()> {
    let [nx, nz] = site.cells.map(|x| x as usize);
    let mut f = Field::allocate(site, nx, nz, 0, false, false, false)?;
    f.load_liquids(
        &water
            .liquids
            .iter()
            .map(|l| l.columns.get(&site.id).map(String::as_str))
            .collect::<Vec<_>>(),
    )
}

pub(crate) fn empty_parcel(v: &[f32; MAX_LIQUIDS]) -> bool {
    v.iter().all(|x| *x == 0.)
}

pub(crate) fn valid_parcel(
    parts: &[f32; MAX_LIQUIDS],
    volume: f32,
    document: &super::super::Document,
) -> bool {
    let n = document.simulated_water().map_or(0, |w| w.liquids.len());
    parts
        .iter()
        .enumerate()
        .all(|(i, x)| x.is_finite() && *x >= 0. && (i < n || *x == 0.))
        && parts.iter().sum::<f32>() <= volume * 1.0001
}
