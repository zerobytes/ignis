//! Immutable planting-time fields. The same planetary direction samples the same
//! habitat after a player rebase, a grass-window move or a camera change.
use super::{
    Pose,
    population::{Band, band, valid_band},
    residency::Anchor,
};
use crate::{
    earthwork,
    model::{Light, Result, invalid},
    physics::Simulation,
    terrain_workshop::Climate,
};
use glam::{DVec2, DVec3};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Region {
    pub center: Pose,
    pub cells: [u16; 2],
    pub spacing_meters: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub climate: Option<Climate>,
    /// Project this site's centre onto the region centre, one metre per metre.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub earthwork_snapshot: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub grass: Option<Response>,
}

#[derive(Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Response {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub light: Option<Band>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub moisture: Option<Band>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub temperature_celsius: Option<Band>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub water_depth_meters: Option<Band>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub top_layer_meters: Option<Band>,
    /// Unlisted and unknown materials are neutral.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub materials: BTreeMap<String, f64>,
}
impl Response {
    pub(super) fn validate(&self) -> Result<()> {
        for (range, min, max) in [
            (self.light, 0., 1.),
            (self.moisture, 0., 1.),
            (self.temperature_celsius, -1e6, 1e6),
            (self.water_depth_meters, 0., 1e6),
            (self.top_layer_meters, 0., 1e6),
        ] {
            if let Some(b) = range
                && (!valid_band(b) || b[0] < min || b[3] > max)
            {
                return Err(invalid(
                    "Habitat needs ordered response bands within the channel domain",
                ));
            }
        }
        if self.materials.len() > earthwork::MAX_MATERIALS
            || self
                .materials
                .iter()
                .any(|(id, v)| !earthwork::valid_id(id) || !(0.0..=1.).contains(v))
        {
            return Err(invalid(
                "Habitat needs Earthwork material IDs and weights in 0..1",
            ));
        }
        Ok(())
    }
    pub(super) fn fit(&self, sample: &Sample<'_>) -> f64 {
        let weight = |b: Option<Band>, v| b.zip(v).map_or(1., |(b, v)| band(b, v));
        weight(self.light, sample.light)
            * weight(self.moisture, sample.moisture)
            * weight(self.temperature_celsius, sample.temperature_celsius)
            * weight(self.water_depth_meters, sample.water_depth_meters)
            * weight(self.top_layer_meters, sample.top_layer_meters)
            * sample
                .material
                .and_then(|id| self.materials.get(id))
                .copied()
                .unwrap_or(1.)
    }
}

#[derive(Default, Serialize)]
pub(super) struct Sample<'a> {
    light: Option<f64>,
    moisture: Option<f64>,
    moisture_source: Option<&'static str>,
    temperature_celsius: Option<f64>,
    temperature_source: Option<&'static str>,
    material: Option<&'a str>,
    top_layer_meters: Option<f64>,
    water_depth_meters: Option<f64>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Column {
    top: Option<(u8, f32)>,
    water: Option<f32>,
    saturation: Option<f64>,
    loose: Option<f32>,
    air: Option<f64>,
}
const MAX_BYTES: u64 = 64 * 1024 * 1024;

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Site {
    version: u16,
    source: String,
    tick: u64,
    size: [usize; 2],
    step: f64,
    #[serde(deserialize_with = "material_ids")]
    ids: Vec<String>,
    #[serde(deserialize_with = "columns")]
    columns: Vec<Column>,
}
fn material_ids<'de, D: serde::Deserializer<'de>>(
    d: D,
) -> std::result::Result<Vec<String>, D::Error> {
    crate::terrain::limited::<D, String, { earthwork::MAX_MATERIALS }>(d)
}
fn columns<'de, D: serde::Deserializer<'de>>(d: D) -> std::result::Result<Vec<Column>, D::Error> {
    crate::terrain::limited::<
        D,
        Column,
        { earthwork::MAX_CELLS as usize * earthwork::MAX_CELLS as usize },
    >(d)
}
impl Site {
    fn snapshot(sim: &Simulation, id: &str) -> Result<Self> {
        let e = &sim.earthwork;
        let doc = &e.document;
        let g = doc
            .site(id)
            .and_then(|i| e.grids.get(i))
            .ok_or_else(|| invalid(format!("Unknown habitat Earthwork site '{id}'")))?;
        let weather = g
            .weather
            .as_ref()
            .zip(doc.weather.as_ref())
            .filter(|(_, w)| !w.visual_only);
        let columns = g
            .columns
            .iter()
            .enumerate()
            .map(|(i, c)| {
                let top = c.layers.last().map(|l| (l.material, l.thickness));
                Column {
                    top,
                    water: doc.simulated_water().map(|_| g.water_depth(i)),
                    saturation: weather.and_then(|(s, w)| s.soil_saturation(w, i, top?.0)),
                    loose: doc.loose.as_ref().map(|_| g.moisture[i]),
                    air: weather
                        .map(|(_, w)| w.air(sim.tick as f64 / 60., f64::from(g.column_top(i)))),
                }
            })
            .collect();
        Ok(Self {
            version: 1,
            source: id.to_owned(),
            tick: sim.tick,
            size: [g.nx, g.nz],
            step: f64::from(g.cell),
            ids: doc.materials.iter().map(|m| m.id.clone()).collect(),
            columns,
        })
    }
    fn validate(&self) -> Result<()> {
        if self.version != 1
            || !earthwork::valid_id(&self.source)
            || !self
                .size
                .iter()
                .all(|&n| (2..=earthwork::MAX_CELLS as usize).contains(&n))
            || self.columns.len() != self.size[0] * self.size[1]
            || !(0.1..=4.).contains(&self.step)
            || self.ids.is_empty()
            || self.ids.len() > earthwork::MAX_MATERIALS
            || self
                .ids
                .iter()
                .enumerate()
                .any(|(i, id)| !earthwork::valid_id(id) || self.ids[..i].contains(id))
            || self.columns.iter().any(|c| {
                c.top.is_some_and(|(id, d)| {
                    usize::from(id) >= self.ids.len() || !d.is_finite() || d < 0.
                }) || c.water.is_some_and(|v| !v.is_finite() || v < 0.)
                    || c.saturation
                        .is_some_and(|v| c.top.is_none() || !(0.0..=1.).contains(&v))
                    || c.loose.is_some_and(|v| !(0.0..=1.).contains(&v))
                    || c.air.is_some_and(|v| !v.is_finite())
            })
        {
            return Err(invalid("Invalid Earthwork plant habitat snapshot"));
        }
        Ok(())
    }
    fn load(root: &std::path::Path, path: &str) -> Result<Self> {
        let file = super::environment::file(root, path, MAX_BYTES)?;
        let snapshot: Self = serde_json::from_reader(std::io::BufReader::new(file))
            .map_err(|e| invalid(format!("Invalid plant habitat: {e}")))?;
        snapshot.validate()?;
        Ok(snapshot)
    }
    fn apply<'a>(&'a self, offset: DVec2, sample: &mut Sample<'a>) {
        let [w, h] = self.size;
        let p = offset / self.step + DVec2::new(w as f64, h as f64) * 0.5;
        if p.x < 0. || p.y < 0. || p.x >= w as f64 || p.y >= h as f64 {
            return;
        }
        let c = &self.columns[p.y as usize * w + p.x as usize];
        sample.material = c.top.map(|(id, _)| self.ids[id as usize].as_str());
        sample.top_layer_meters = Some(c.top.map_or(0., |(_, d)| f64::from(d)));
        sample.water_depth_meters = c.water.map(f64::from);
        if let Some(t) = c.air {
            sample.temperature_celsius = Some(t);
            sample.temperature_source = Some("earthwork_weather_air");
        }
        if let Some(s) = c.saturation {
            sample.moisture = Some(s);
            sample.moisture_source = Some("earthwork_soil_saturation");
        } else if let Some(m) = c.loose {
            sample.moisture = Some(f64::from(m));
            sample.moisture_source = Some("earthwork_loose_indicator");
        }
    }
}

/// Export the live column state while Earthwork is still in its own frame.
/// Scene recipes alone cannot carry transient pore water or loose moisture.
pub(crate) fn export(sim: &Simulation, id: &str) -> Result<Vec<u8>> {
    let site = Site::snapshot(sim, id)?;
    site.validate()?;
    let bytes = serde_json::to_vec(&site).map_err(|e| invalid(e.to_string()))?;
    if bytes.len() as u64 > MAX_BYTES {
        return Err(invalid("Plant habitat exceeds 64 MiB"));
    }
    Ok(bytes)
}

pub(super) struct Field {
    center: Anchor,
    half: DVec2,
    step: f64,
    width: usize,
    light: Vec<f64>,
    climate: Option<Vec<DVec2>>,
    site: Option<Site>,
}

impl Region {
    pub(super) fn validate(&self, doc: &super::Document) -> Result<Anchor> {
        let anchor = Anchor::new(doc, self.center)?;
        let step = self.spacing_meters;
        if !self.cells.iter().all(|c| (2..=512).contains(c)) || !(0.05..=1000.).contains(&step) {
            return Err(invalid(
                "Habitat needs 2..512 cells per side and spacing 0.05..1000 m",
            ));
        }
        if let Some(c) = &self.climate {
            c.validate()?;
        }
        if let Some(g) = &self.grass {
            g.validate()?;
        }
        let [w, h] = self.cells.map(|n| usize::from(n) + 1);
        doc.budget(w * h)?;
        Ok(anchor)
    }

    pub(super) fn prepare(
        &self,
        root: &std::path::Path,
        anchor: Anchor,
        world: &super::runtime::World,
        light: &Light,
    ) -> Result<Field> {
        let site = self
            .earthwork_snapshot
            .as_deref()
            .map(|path| Site::load(root, path))
            .transpose()?;
        let sampler = &world.sampler;
        let [w, h] = self.cells.map(|n| usize::from(n) + 1);
        let step = self.spacing_meters;
        let half = DVec2::new((w - 1) as f64, (h - 1) as f64) * step * 0.5;
        let pos = |i: usize| {
            let p = DVec2::new((i % w) as f64, (i / w) as f64) * step - half;
            DVec3::new(p.x, 0., p.y)
        };
        let mut points = Vec::with_capacity(w * h);
        let mut heights = Vec::with_capacity(w * h);
        for i in 0..w * h {
            let unit = anchor.unproject(pos(i)).0;
            let height = sampler.height(unit);
            heights.push(height);
            points.push(anchor.project(unit, height));
        }
        // Work in the fixed region basis. Light.direction follows photon travel.
        let sun = anchor.basis.transpose() * -world.global_light.normalize();
        let ambient = f64::from(light.ambient);
        let direct = (1. - ambient)
            * f64::from(light.direct_intensity)
            * DVec3::from(light.direct_color.map(f64::from))
                .dot(DVec3::new(0.2126, 0.7152, 0.0722));
        let mut exposure = Vec::with_capacity(w * h);
        for i in 0..w * h {
            let x = i % w;
            let dx =
                points[if x + 1 < w { i + 1 } else { i }] - points[if x > 0 { i - 1 } else { i }];
            let dz = points[(i + w).min((h - 1) * w + x)] - points[i.saturating_sub(w).max(x)];
            let normal = dz
                .cross(dx)
                .try_normalize()
                .ok_or_else(|| invalid("Degenerate habitat terrain normal"))?;
            exposure.push((ambient + direct * normal.dot(sun).max(0.)).clamp(0., 1.));
        }
        let climate = if let Some(c) = &self.climate {
            let (area, filled) = crate::terrain_workshop::drainage_potential(&heights, w, step);
            let mut data = Vec::with_capacity(w * h);
            for (i, &y) in heights.iter().enumerate() {
                let (m, t) =
                    c.conditions(pos(i).with_y(y), y, area[i], (filled[i] - y).max(0.), step);
                if !m.is_finite() || !t.is_finite() || t.abs() > 1e6 {
                    return Err(invalid("Invalid regional habitat climate"));
                }
                data.push(DVec2::new(m, t));
            }
            Some(data)
        } else {
            None
        };
        Ok(Field {
            center: anchor,
            half,
            step,
            width: w,
            light: exposure,
            climate,
            site,
        })
    }
}

impl Field {
    pub(super) fn sample(&self, unit: DVec3) -> Sample<'_> {
        let mut s = Sample::default();
        // Invert the tangent projection. Orthographic projection would also
        // admit the antipode, and drift with a root's height above the datum.
        let up = self.center.basis.y_axis;
        let cosine = up.dot(unit);
        if cosine <= 0. {
            return s;
        }
        let d = self.center.basis.transpose() * (unit - up);
        let offset = DVec2::new(d.x, d.z)
            * ((self.center.radius + self.center.pose.altitude_meters) / cosine);
        if offset.abs().cmpgt(self.half).any() {
            return s;
        }
        let p = (offset + self.half) / self.step;
        let w = self.width;
        let x = (p.x as usize).min(w - 2);
        let z = (p.y as usize).min(self.light.len() / w - 2);
        let i = z * w + x;
        let a = (p.x - x as f64).clamp(0., 1.);
        let b = (p.y - z as f64).clamp(0., 1.);
        let weights = [
            (i, (1. - a) * (1. - b)),
            (i + 1, a * (1. - b)),
            (i + w, (1. - a) * b),
            (i + w + 1, a * b),
        ];
        s.light = Some(
            weights
                .iter()
                .map(|&(j, k)| self.light[j] * k)
                .sum::<f64>()
                .clamp(0., 1.),
        );
        if let Some(data) = &self.climate {
            let c = weights.iter().map(|&(j, k)| data[j] * k).sum::<DVec2>();
            s.moisture = Some(c.x.clamp(0., 1.));
            s.moisture_source = Some("terrain_drainage_estimate");
            s.temperature_celsius = Some(c.y);
            s.temperature_source = Some("climate_lapse_estimate");
        }
        if let Some(site) = &self.site {
            site.apply(offset, &mut s);
        }
        s
    }
    pub(super) fn inspect(
        &self,
        unit: DVec3,
        config: &super::environment::Config,
    ) -> serde_json::Value {
        let sample = self.sample(unit);
        let fit = |r: Option<&Response>| r.map_or(1., |r| r.fit(&sample));
        let multipliers = config
            .populations
            .iter()
            .map(|p| {
                p.species
                    .iter()
                    .map(|s| fit(s.niche.habitat.as_ref()))
                    .collect::<Vec<_>>()
            })
            .collect::<Vec<_>>();
        serde_json::json!({
            "earthwork":self.site.as_ref().map(|s|serde_json::json!({"site":s.source,"tick":s.tick,"cells":s.size,"cell_meters":s.step})),
            "at_actor":sample,
            "light_model":"scene_ambient_and_unoccluded_terrain_incidence",
            "grass_multiplier":fit(config.habitat.as_ref().and_then(|h|h.grass.as_ref())),
            "species_multipliers":multipliers
        })
    }
}
